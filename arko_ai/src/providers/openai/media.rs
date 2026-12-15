//! Audio travels inline on both routes. Hosted video reads need an API key
//! and can't be combined with tools that hand control back to the caller.
//! <https://developers.openai.com/api/reference/resources/responses/methods/create>

use super::*;
use crate::Recording;
use crate::media::{MAX_AUDIO_URL_BYTES, MAX_DECODED_AUDIO_BYTES, PCM_SAMPLE_RATE, extension};
use base64::engine::general_purpose::STANDARD;
use bytes::Bytes;
use serde_json::json;
use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt;
use tokio::sync::{Mutex, OnceCell};
use tokio::time::Instant;

mod duration;

const FILE_LIFETIME: u64 = 86400;
const MAX_INLINE: usize = 512 << 20;

pub(super) fn check_video_route(
    conversation: &Conversation,
    config: &GenerationConfig,
    login: bool,
) -> Result<(), Error> {
    if !conversation
        .messages
        .iter()
        .rev()
        .take_while(|message| message.role != Role::Assistant)
        .flat_map(|m| &m.content)
        .any(|part| matches!(part, Content::Video(_)))
    {
        return Ok(());
    }
    conversation
        .model
        .check_recording_route(
            crate::media::Kind::Video,
            login,
            config.offered_tools().is_some(),
        )
        .map_err(Error::UnsupportedFeature)
}

/// Keeps completed calls and their matching results in response order. Save
/// the digest instead of an expiring file ID so a resumed conversation can
/// replay each call with the new ID for the same video.
pub(super) fn keep_video_pairs(items: &mut Vec<Value>, videos: &BTreeMap<String, String>) {
    let mut pairs = HashSet::new();
    let mut calls = HashSet::new();
    for item in items.iter() {
        let Some(id) = item["call_id"].as_str() else {
            continue;
        };
        if item["status"]
            .as_str()
            .is_some_and(|status| status != "completed")
        {
            continue;
        }
        match item["type"].as_str() {
            Some(kind @ ("video_read_call" | "video_metadata_call")) => {
                calls.insert((id.to_owned(), kind.to_owned()));
            }
            Some(kind @ ("video_read_call_output" | "video_metadata_call_output"))
                if calls
                    .contains(&(id.to_owned(), kind.trim_end_matches("_output").to_owned())) =>
            {
                pairs.insert((id.to_owned(), kind.trim_end_matches("_output").to_owned()));
            }
            _ => {}
        }
    }
    items.retain_mut(|item| {
        if !item["type"]
            .as_str()
            .is_some_and(|kind| kind.starts_with("video_"))
        {
            return true;
        }
        if !item["call_id"].as_str().is_some_and(|id| {
            pairs.contains(&(
                id.to_owned(),
                item["type"]
                    .as_str()
                    .unwrap_or_default()
                    .trim_end_matches("_output")
                    .to_owned(),
            ))
        }) {
            return false;
        }
        if let Some(hash) = item["file_id"].as_str().and_then(|id| videos.get(id)) {
            item["file_id"] = format!("sha256:{hash}").into();
        }
        true
    });
}

#[derive(Default)]
pub(super) struct Uploads {
    files: Mutex<BTreeMap<[u8; 32], Arc<Upload>>>,
}

struct Upload {
    started: Instant,
    id: OnceCell<String>,
}

impl Uploads {
    async fn entry(&self, key: [u8; 32]) -> Arc<Upload> {
        let now = Instant::now();
        let mut files = self.files.lock().await;
        files.retain(|_, file| now.duration_since(file.started).as_secs() < FILE_LIFETIME - 60);
        files
            .entry(key)
            .or_insert_with(|| {
                Arc::new(Upload {
                    started: now,
                    id: OnceCell::new(),
                })
            })
            .clone()
    }
}

#[derive(Default, Clone, Copy)]
struct Budget {
    inline: usize,
    audio: usize,
}

impl Budget {
    fn image(&mut self, url: &str) {
        if url.starts_with("data:") {
            self.inline += url.len();
        }
    }

    fn audio(&mut self, encoded: usize, decoded: usize) -> Result<(), Error> {
        if encoded > MAX_AUDIO_URL_BYTES {
            return Err(Error::InvalidRequest(
                "Inline audio exceeds 50 MiB after base64 encoding. Use a shorter clip.".into(),
            ));
        }
        self.inline += encoded;
        self.audio = self.audio.saturating_add(decoded);
        self.check()
    }

    fn check(&self) -> Result<(), Error> {
        if self.inline >= MAX_INLINE || self.audio > MAX_DECODED_AUDIO_BYTES {
            return Err(Error::InvalidRequest("A request must have less than 512 MiB of inline media and at most 64 MiB of decoded audio. Start a new conversation with fewer clips.".into()));
        }
        Ok(())
    }
}

// WAV stores its byte rate and data length in separate, even-padded chunks.
fn wav_seconds(bytes: &[u8]) -> Option<f64> {
    if bytes.get(..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
        return None;
    }
    let mut chunks = &bytes[12..];
    let mut rate = None;
    while chunks.len() >= 8 {
        let len = u32::from_le_bytes(chunks[4..8].try_into().ok()?) as usize;
        match &chunks[..4] {
            b"fmt " if len >= 16 => {
                let byte_rate = u32::from_le_bytes(chunks.get(16..20)?.try_into().ok()?);
                if byte_rate > 0 {
                    rate = Some(byte_rate);
                }
            }
            b"data" => return Some(len.min(chunks.len() - 8) as f64 / f64::from(rate?)),
            _ => {}
        }
        chunks = chunks.get(8usize.checked_add(len)?.checked_add(len % 2)?..)?;
    }
    None
}

async fn inline_audio(file: &Recording, name: &str, budget: &mut Budget) -> Result<Value, Error> {
    let mime = file.mime_type();
    let mut url = format!("data:{mime};base64,");
    let encoded = url.len() + file.len().div_ceil(3) * 4;
    let mut next = *budget;
    if next.audio(encoded, 0).is_err() && encoded <= MAX_AUDIO_URL_BYTES {
        return Ok(omission(name, "512 MiB inline media"));
    }
    if encoded > MAX_AUDIO_URL_BYTES {
        return Err(Error::InvalidRequest(
            "Inline audio exceeds 50 MiB. Use a shorter clip.".into(),
        ));
    }
    let bytes = file.read().await?;
    let pcm = mime == "audio/pcm";
    // Variable-rate audio may need a pass over all the frame headers.
    let format = mime.to_owned();
    let (bytes, seconds) = tokio::task::spawn_blocking(move || {
        let seconds = duration::seconds(&format, &bytes);
        (bytes, seconds)
    })
    .await
    .map_err(|err| Error::ApiError(err.to_string()))?;
    if let Some(seconds) = seconds {
        if seconds > 1200.0 {
            return Err(Error::InvalidRequest(
                "Audio exceeds 20 minutes. Use a shorter clip.".into(),
            ));
        }
        // OpenAI decodes to 24 kHz mono PCM16.
        if next.audio(0, (seconds * 48000.0).ceil() as usize).is_err() {
            return Ok(omission(name, "64 MiB decoded audio"));
        }
    } else {
        log::warn!(
            "Couldn't measure the duration of {name} ({mime}). OpenAI will check its duration and decoded size."
        );
    }
    *budget = next;
    let url = tokio::task::spawn_blocking(move || {
        url.reserve(encoded - url.len());
        STANDARD.encode_string(bytes, &mut url);
        url
    })
    .await
    .map_err(|err| Error::ApiError(err.to_string()))?;
    let mut item = json!({"type":"input_audio"});
    item["audio_url"] = Value::String(url);
    if pcm {
        item["format"] = json!({"type":"audio/pcm", "sample_rate": PCM_SAMPLE_RATE});
    }
    Ok(item)
}

fn omission(name: &str, limit: &str) -> Value {
    let text =
        format!("[{name} left out because the request would exceed OpenAI's {limit} limit.]");
    log::warn!("{text}");
    json!({"type":"input_text", "text":text})
}

fn parts(input: &mut OpenAIInputEntry) -> &mut [OpenAIContentItem] {
    match input {
        OpenAIInputEntry::Message(OpenAIInputMessage {
            content: Some(OpenAIContent::Array(items)),
            ..
        })
        | OpenAIInputEntry::FunctionCallOutput(OpenAIInputFunctionCallOutput {
            output: OpenAIContent::Array(items),
            ..
        }) => items,
        _ => &mut [],
    }
}

// Drop both halves of a read if its video was left out or the output
// doesn't fit. The video itself is still available for a new read.
fn replay_reads(
    input: &mut Vec<OpenAIInputEntry>,
    videos: &BTreeMap<String, String>,
    mut budget: Budget,
) {
    let mut available = HashSet::new();
    for entry in &mut *input {
        let OpenAIInputEntry::Item(value) = entry else {
            continue;
        };
        if !matches!(
            value["type"].as_str(),
            Some("video_read_call" | "video_metadata_call")
        ) {
            continue;
        }
        if let Some(hash) = value["file_id"]
            .as_str()
            .and_then(|s| s.strip_prefix("sha256:"))
        {
            let Some((id, _)) = videos.iter().find(|(_, h)| **h == hash) else {
                continue;
            };
            value["file_id"] = Value::String(id.clone());
        }
        if !videos.is_empty()
            && let Some(call) = value["call_id"].as_str()
        {
            available.insert(call.to_owned());
        }
    }
    for entry in input.iter().rev() {
        let OpenAIInputEntry::Item(value) = entry else {
            continue;
        };
        if value["type"] != "video_read_call_output" {
            continue;
        }
        let Some(call) = value["call_id"]
            .as_str()
            .filter(|id| available.contains(*id))
        else {
            continue;
        };
        let mut next = budget;
        for frame in value["output"]["frames"].as_array().into_iter().flatten() {
            if let Some(url) = frame["image_url"].as_str() {
                next.image(url);
            }
        }
        if let Some(url) = value["output"]["audio"]["audio_url"].as_str() {
            let decoded = url
                .split_once(',')
                .map_or(0, |(_, data)| data.trim_end_matches('=').len() * 3 / 4);
            if next.audio(url.len(), decoded).is_err() {
                available.remove(call);
                continue;
            }
        }
        if next.check().is_ok() {
            budget = next;
        } else {
            available.remove(call);
        }
    }
    input.retain(|entry| {
        let OpenAIInputEntry::Item(value) = entry else {
            return true;
        };
        !value["type"]
            .as_str()
            .is_some_and(|kind| kind.starts_with("video_"))
            || value["call_id"]
                .as_str()
                .is_some_and(|id| available.contains(id))
    });
}

impl OpenAIClient {
    pub(super) async fn prepare_media(
        &self,
        request: &mut OpenAIRequest,
        auth: &OpenAIAuth,
    ) -> Result<BTreeMap<String, String>, Error> {
        let mut videos = BTreeMap::<String, String>::new();
        let mut budget = Budget::default();
        for part in request.input.iter_mut().flat_map(parts) {
            if let OpenAIContentItem::InputImage { image_url } = part {
                budget.image(image_url);
            }
        }
        budget.check()?;
        // New unsupported video inputs were refused in build_request. A
        // change of login or tools can also make older videos unavailable.
        let hosted = matches!(auth, OpenAIAuth::ApiKey(_)) && request.tools.is_none();
        for part in request.input.iter_mut().flat_map(parts).rev() {
            let OpenAIContentItem::Recording { file, name } = part else {
                continue;
            };
            let prepared = if file.mime_type().starts_with("audio/") {
                inline_audio(file, name, &mut budget).await?
            } else if hosted {
                let id = self.upload_video(auth, file).await?;
                videos.insert(id.clone(), file.sha256().to_owned());
                json!({"type":"input_video_reference", "execution":"server", "file_id":id})
            } else {
                json!({"type":"input_text", "text":"[Video left out because this request can't take it.]"})
            };
            *part = OpenAIContentItem::Prepared(prepared);
        }
        replay_reads(&mut request.input, &videos, budget);
        if !videos.is_empty() {
            request.tools = Some(vec![OpenAIToolDef::VideoRead {
                execution: "server",
            }]);
        }
        Ok(videos)
    }

    async fn upload_video(&self, auth: &OpenAIAuth, file: &Recording) -> Result<String, Error> {
        let OpenAIAuth::ApiKey(owner) = auth else {
            return Err(Error::UnsupportedFeature(
                "The ChatGPT login doesn't take video.".into(),
            ));
        };
        let mime = file.mime_type();
        let ext = extension(mime)
            .ok_or_else(|| Error::InvalidRequest(format!("Unsupported recording type {mime}")))?;
        let base = self
            .base_url
            .as_deref()
            .unwrap_or(OPENAI_BASE_URL)
            .trim_end_matches('/');
        // File IDs belong to the endpoint and account that created them.
        let key = Sha256::new()
            .chain_update(base)
            .chain_update([0])
            .chain_update(owner)
            .chain_update([0])
            .chain_update(mime)
            .chain_update(file.sha256())
            .finalize()
            .into();
        let entry = self.uploads.entry(key).await;
        let id = entry.id.get_or_try_init(|| async {
            let mut source = file.open().await?;
            let boundary = uuid::Uuid::new_v4();
            let mut header = String::new();
            for (field, value) in [("purpose", "user_data"), ("expires_after[anchor]", "created_at"), ("expires_after[seconds]", &FILE_LIFETIME.to_string())] {
                header.push_str(&format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"\r\n\r\n{value}\r\n"));
            }
            header.push_str(&format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"recording.{ext}\"\r\nContent-Type: {mime}\r\n\r\n"));
            let end = format!("\r\n--{boundary}--\r\n");
            let length = header.len() + file.len() + end.len();
            let body = async_stream::stream! {
                yield Ok::<_, std::io::Error>(Bytes::from(header));
                let mut buffer = vec![0; 64 * 1024];
                loop {
                    match source.read(&mut buffer).await {
                        Ok(0) => break,
                        Ok(n) => yield Ok(Bytes::copy_from_slice(&buffer[..n])),
                        Err(error) => { yield Err(error); return; }
                    }
                }
                yield Ok(Bytes::from(end));
            };
            let response = Self::apply_auth_headers(auth, self.http_client.post(format!("{base}/files")))
                .header("Content-Type", format!("multipart/form-data; boundary={boundary}"))
                .header("Content-Length", length)
                // Allow five minutes for setup and at least 128 KiB/s for the body.
                .timeout(Duration::from_secs(300 + length.div_ceil(128 << 10) as u64))
                .body(reqwest::Body::wrap_stream(body)).send().await?;
            if !response.status().is_success() {
                return Err(response_error("OpenAI file upload", response.status(), retry_after_from_headers(&response), &response.text().await?));
            }
            let uploaded: Value = response.json().await?;
            uploaded["id"].as_str().filter(|id| !id.is_empty()).map(String::from).ok_or_else(|| Error::ApiError("File upload returned no ID.".into()))
        }).await?;
        Ok(id.clone())
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_follow_up_instruction_does_not_hide_a_new_video() {
        let mut conversation = Conversation::new(crate::Model::openai_gpt_6_3_astra());
        conversation.add_user_message_with_contents(vec![Content::Video(crate::Media::Recording(
            Recording::from_bytes(b"clip", "video/mp4").unwrap(),
        ))]);
        conversation.add_user_message("Describe this clip.");
        let config = GenerationConfig::default();
        assert!(check_video_route(&conversation, &config, true).is_err());
        conversation
            .add_assistant_message("A field.")
            .add_user_message("Go on.");
        assert!(check_video_route(&conversation, &config, true).is_ok());
    }

    #[tokio::test]
    async fn compressed_audio_counts_towards_both_limits() {
        let clip = |seconds: u32| {
            let mut bytes = b"\0\0\0$moov\0\0\0\x1cmvhd".to_vec();
            bytes.extend([0; 12]);
            bytes.extend(1000u32.to_be_bytes());
            bytes.extend((seconds * 1000).to_be_bytes());
            Recording::from_bytes(&bytes, "audio/mp4").unwrap()
        };
        let mut budget = Budget::default();
        let error = inline_audio(&clip(1201), "clip", &mut budget)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("20 minutes"));
        assert_eq!(
            inline_audio(&clip(1200), "new", &mut budget).await.unwrap()["type"],
            "input_audio"
        );
        assert_eq!(budget.audio, 1200 * 48_000);
        assert_eq!(
            inline_audio(&clip(200), "old", &mut budget).await.unwrap(),
            omission("old", "64 MiB decoded audio")
        );
        assert_eq!(budget.audio, 1200 * 48_000);
    }

    #[test]
    fn request_limits_count_each_clip_and_inline_images() {
        let mut budget = Budget::default();
        assert!(budget.audio(MAX_AUDIO_URL_BYTES + 1, 0).is_err());
        budget
            .audio(MAX_AUDIO_URL_BYTES, MAX_DECODED_AUDIO_BYTES / 2)
            .unwrap();
        budget
            .audio(MAX_AUDIO_URL_BYTES, MAX_DECODED_AUDIO_BYTES / 2)
            .unwrap();
        assert!(budget.audio(0, 1).is_err());
        let mut budget = Budget {
            inline: MAX_INLINE - 5,
            ..Default::default()
        };
        budget.image("data:");
        assert!(budget.check().is_err());
    }

    #[tokio::test]
    async fn raw_pcm_declares_the_sample_rate() {
        let clip = Recording::from_bytes(&[0, 1], "audio/pcm").unwrap();
        let part = inline_audio(&clip, "clip", &mut Budget::default())
            .await
            .unwrap();
        assert_eq!(
            part,
            json!({"type":"input_audio", "audio_url":"data:audio/pcm;base64,AAE=", "format":{"type":"audio/pcm", "sample_rate":16000}})
        );
    }

    #[tokio::test]
    async fn rejects_wav_longer_than_twenty_minutes() {
        let mut wav = super::super::media_tests::tone();
        wav[28..32].copy_from_slice(&64u32.to_le_bytes());
        let clip = Recording::from_bytes(&wav, "audio/wav").unwrap();
        let error = inline_audio(&clip, "clip", &mut Budget::default())
            .await
            .unwrap_err();
        assert!(error.to_string().contains("20 minutes"));
    }

    #[test]
    fn incomplete_reads_do_not_survive_replay() {
        let mut items = vec![
            json!({"type":"video_read_call", "call_id":"x"}),
            json!({"type":"video_metadata_call_output", "call_id":"x"}),
            json!({"type":"video_read_call_output", "call_id":"y"}),
            json!({"type":"message"}),
        ];
        keep_video_pairs(&mut items, &BTreeMap::new());
        assert_eq!(items, [json!({"type":"message"})]);
    }
}
