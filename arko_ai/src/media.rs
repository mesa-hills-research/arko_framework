//! Audio and video attachments. Check a recording with [`Model::check_recording`]
//! before reading or encoding it.

use crate::{Content, Conversation, Error, Media, Model, Provider, Role};

const GEMINI_FILE_BYTES: usize = 2_000_000_000;
// OpenRouter sends recordings inline. Arko caps the whole request because
// the catalog doesn't give the upstream provider's byte limit.
pub(crate) const OPENROUTER_REQUEST_BYTES: usize = 100_000_000;
pub const MAX_VIDEO_BYTES: usize = 512 * 1024 * 1024;
pub const MAX_AUDIO_BYTES: usize = 100 * 1024 * 1024;
pub const MAX_AUDIO_URL_BYTES: usize = 50 * 1024 * 1024;
pub const MAX_DECODED_AUDIO_BYTES: usize = 64 * 1024 * 1024;
/// Raw `.pcm` files have no header. Use signed 16-bit little-endian mono at 16 kHz.
pub const PCM_SAMPLE_RATE: usize = 16_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Audio,
    Video,
}

impl Kind {
    pub fn max_bytes(self) -> usize {
        match self {
            Self::Audio => MAX_AUDIO_BYTES,
            Self::Video => MAX_VIDEO_BYTES,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Audio => "audio",
            Self::Video => "video",
        }
    }

    /// Recognizes supported containers by signature. Raw PCM needs a file extension.
    pub fn sniff(head: &[u8], name: &str) -> Option<(Self, &'static str)> {
        let starts = |magic: &[u8]| head.starts_with(magic);
        let at =
            |offset: usize, magic: &[u8]| head.get(offset..offset + magic.len()) == Some(magic);
        let ext = |suffix: &str| {
            name.rsplit_once('.')
                .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case(suffix))
        };
        let audio = |mime| Some((Self::Audio, mime));
        let video = |mime| Some((Self::Video, mime));
        if starts(b"RIFF") && at(8, b"WAVE") {
            return audio("audio/wav");
        }
        if starts(b"RIFF") && at(8, b"AVI ") {
            return video("video/x-msvideo");
        }
        if starts(b"fLaC\x00") || starts(b"fLaC\x80") {
            return audio("audio/flac");
        }
        if starts(b"FORM") && (at(8, b"AIFF") || at(8, b"AIFC")) {
            return audio("audio/aiff");
        }
        if matches!(head, [0xff, 0xf0 | 0xf1 | 0xf8 | 0xf9, ..]) {
            return audio("audio/aac");
        }
        if starts(b"\0\0\x01\xba") || starts(b"\0\0\x01\xb3") {
            return video("video/mpeg");
        }
        if starts(b"FLV\x01") {
            return video("video/x-flv");
        }
        if starts(b"\x30\x26\xb2\x75\x8e\x66\xcf\x11\xa6\xd9\x00\xaa\x00\x62\xce\x6c") && ext("wmv")
        {
            return video("video/wmv");
        }
        if at(4, b"ftyp") {
            return match head.get(8..12).unwrap_or_default() {
                [b'3', b'g', b'p', _] => video("video/3gpp"),
                b"heic" | b"heix" | b"hevc" | b"hevx" | b"heim" | b"heis" | b"mif1" | b"msf1"
                | b"heif" | b"avif" | b"avis" => None,
                b"qt  " => video("video/quicktime"),
                b"M4A " | b"M4B " => audio("audio/mp4"),
                _ if ext("m4a") => audio("audio/mp4"),
                _ => video("video/mp4"),
            };
        }
        if starts(&[0x1a, 0x45, 0xdf, 0xa3]) {
            if !head.windows(4).take(64).any(|window| window == b"webm") {
                return video("video/x-matroska");
            }
            // WebM TrackEntry codecs start with A_ for audio and V_ for video.
            let codec = |prefix: &[u8]| head.windows(prefix.len()).any(|part| part == prefix);
            return if ext("weba")
                || ((codec(b"A_OPUS") || codec(b"A_VORBIS")) && !codec(b"V_VP") && !codec(b"V_AV1"))
            {
                audio("audio/webm")
            } else {
                video("video/webm")
            };
        }
        let id3 = starts(b"ID3") && matches!(head.get(3), Some(2..=4)) && head.get(4) == Some(&0);
        if id3 || matches!(head, [0xff, 0xfa | 0xfb | 0xf2 | 0xf3 | 0xe2 | 0xe3, ..]) {
            return audio("audio/mpeg");
        }
        if starts(b"OggS\0") {
            return audio("audio/ogg");
        }
        (ext("pcm") && (head.contains(&0) || std::str::from_utf8(head).is_err()))
            .then_some((Self::Audio, "audio/pcm"))
    }
}

/// Labels a recording for models that receive it after the turn's results.
pub fn recording_label(kind: Kind, tool: &str, call_id: &str, description: &str) -> String {
    let name = match kind {
        Kind::Audio => "Audio",
        Kind::Video => "Video",
    };
    format!("{name} from tool {tool}, call {call_id}: {description}")
}

/// Returns the OpenAI file extension.
/// <https://developers.openai.com/api/docs/guides/audio-understanding>
/// <https://developers.openai.com/api/docs/guides/tools-video-understanding>
pub(crate) fn extension(mime: &str) -> Option<&'static str> {
    Some(match mime {
        "audio/wav" => "wav",
        "audio/mpeg" => "mp3",
        "audio/mp4" => "m4a",
        "audio/ogg" => "ogg",
        "audio/pcm" => "pcm",
        "video/webm" | "audio/webm" => "webm",
        "video/mp4" => "mp4",
        "video/quicktime" => "mov",
        "video/x-matroska" => "mkv",
        _ => return None,
    })
}

/// Returns the MIME type used in a Gemini Interactions audio or video block.
/// <https://ai.google.dev/static/api/interactions-v1.openapi.json>
pub(crate) fn gemini_mime(mime: &str) -> Option<&str> {
    Some(match mime {
        "audio/mp4" => "audio/m4a",
        "video/quicktime" => "video/mov",
        "video/x-msvideo" => "video/avi",
        "video/mp4" | "video/mpeg" | "video/mpg" | "video/mov" | "video/avi" | "video/x-flv"
        | "video/webm" | "video/wmv" | "video/3gpp" | "video/jpeg2000" | "audio/wav"
        | "audio/mp3" | "audio/aiff" | "audio/aac" | "audio/ogg" | "audio/flac" | "audio/mpeg"
        | "audio/m4a" | "audio/l16" | "audio/opus" | "audio/alaw" | "audio/mulaw"
        | "audio/webm" => mime,
        _ => return None,
    })
}

/// Returns the audio format or video MIME type for OpenRouter Chat Completions.
/// <https://openrouter.ai/docs/guides/overview/multimodal/audio>
/// <https://openrouter.ai/docs/guides/overview/multimodal/videos>
pub(crate) fn openrouter_format(mime: &str) -> Option<&str> {
    Some(match mime {
        "audio/mpeg" => "mp3",
        "audio/mp4" => "m4a",
        "audio/wav" | "audio/mp3" | "audio/flac" | "audio/m4a" | "audio/ogg" | "audio/aiff"
        | "audio/aac" | "audio/webm" | "audio/opus" => &mime[6..],
        "video/mp4" | "video/mpeg" | "video/mov" | "video/webm" => mime,
        "video/quicktime" => "video/mov",
        _ => return None,
    })
}

/// Returns the number of bytes of base64, including padding.
pub(crate) fn encoded_len(file: &crate::Recording) -> u64 {
    (file.len() as u64).div_ceil(3) * 4
}

/// Encodes inline data after the optional data URL prefix.
pub(crate) async fn encode(file: &crate::Recording, mut prefix: String) -> Result<String, Error> {
    use base64::{Engine as _, prelude::BASE64_STANDARD};
    let bytes = file.read().await?;
    tokio::task::spawn_blocking(move || {
        BASE64_STANDARD.encode_string(bytes, &mut prefix);
        prefix
    })
    .await
    .map_err(|error| Error::InvalidRequest(format!("Couldn't encode the recording. {error}")))
}

/// The last matching result owns the recording. An empty ID marks a tool
/// that omitted its ID. An untagged clip belongs to the user.
pub(crate) fn recording_result<'a>(
    results: &'a crate::Message,
    file: &crate::Recording,
) -> Option<(usize, &'a crate::ToolResult)> {
    let id = file.tool_call_id()?;
    results
        .content
        .iter()
        .filter_map(Content::as_tool_result)
        .enumerate()
        .filter(|(_, result)| result.call_id.as_deref().unwrap_or_default() == id)
        .last()
}

/// Identify a clip in an omission notice without logging a file path or
/// text from the prompt.
pub(crate) fn recording_name(
    file: &crate::Recording,
    position: &mut usize,
    results: Option<&crate::Message>,
) -> String {
    let name = if file.mime_type().starts_with("audio/") {
        "Audio"
    } else {
        "Video"
    };
    if let Some((_, result)) = results.and_then(|message| recording_result(message, file)) {
        let id = result.call_id.as_deref().unwrap_or("unidentified");
        return format!("{name} from tool {}, call {id}", result.name);
    }
    *position += 1;
    let size = match file.len() {
        1 => "1 byte".into(),
        bytes @ ..1000 => format!("{bytes} bytes"),
        bytes @ ..1_000_000 => format!("{} kB", (bytes + 500) / 1000),
        bytes => format!("{} MB", (bytes + 500_000) / 1_000_000),
    };
    format!("{name} clip {position} in this message ({size})")
}

impl Media {
    pub fn recording_kind(&self) -> Option<Kind> {
        match self {
            Self::Recording(file) if file.mime_type().starts_with("video/") => Some(Kind::Video),
            Self::Recording(_) => Some(Kind::Audio),
            Self::Base64 { mime_type, .. } if mime_type.starts_with("video/") => Some(Kind::Video),
            Self::Base64 { mime_type, .. } if mime_type.starts_with("audio/") => Some(Kind::Audio),
            _ => None,
        }
    }
}

impl Model {
    /// Hosted video reads need an API key and no tools that hand control
    /// back to the caller. Other providers use their normal request paths.
    pub fn check_recording_route(
        &self,
        kind: Kind,
        chatgpt: bool,
        functions: bool,
    ) -> Result<(), String> {
        if kind == Kind::Video && self.provider == Provider::OpenAI && self.supports_video_input() {
            if chatgpt {
                return Err("the ChatGPT login doesn't take video".into());
            }
            if functions {
                return Err("OpenAI doesn't take video with function tools".into());
            }
        }
        Ok(())
    }

    /// Checks support and the original file's size before encoding it.
    pub fn check_recording(&self, kind: Kind, mime: &str, bytes: usize) -> Result<(), String> {
        let name = kind.name();
        if !self.supports_recording_input(kind) {
            let via = match self.provider {
                Provider::Antigravity => " through Antigravity",
                Provider::ClaudeCode => " through Claude Code",
                Provider::OpenRouter if self.openrouter_info().is_none() => {
                    " through OpenRouter without catalog information"
                }
                _ => "",
            };
            return Err(format!(
                "model '{}' doesn't take {name}{via}. The Gemini 4 Neon API does.",
                self.id
            ));
        }
        let supported = match self.provider {
            Provider::Google => gemini_mime(mime).is_some(),
            Provider::OpenRouter => openrouter_format(mime).is_some(),
            _ => extension(mime).is_some(),
        };
        if !mime.starts_with(name) || !supported {
            if self.provider == Provider::OpenAI
                && kind == Kind::Video
                && matches!(mime, "video/x-msvideo" | "video/avi")
            {
                return Err("OpenAI needs MP4, MOV, MKV or WebM video instead of AVI".into());
            }
            return Err(format!(
                "model '{}' doesn't take {name} in {mime} format",
                self.id
            ));
        }
        let limit = match (&self.provider, kind) {
            (Provider::Google, _) => GEMINI_FILE_BYTES,
            (Provider::OpenRouter, _) => OPENROUTER_REQUEST_BYTES / 4 * 3,
            (Provider::OpenAI, Kind::Audio) => {
                let prefix = "data:;base64,".len() + mime.len();
                (MAX_AUDIO_URL_BYTES - prefix) / 4 * 3
            }
            _ => kind.max_bytes(),
        };
        if bytes == 0 || bytes > limit {
            return Err(format!(
                "{name} is {bytes} bytes. The limit for '{}' is 1 to {limit} bytes",
                self.id
            ));
        }
        if self.provider == Provider::OpenAI
            && mime == "audio/pcm"
            && (!bytes.is_multiple_of(2) || bytes > 20 * 60 * PCM_SAMPLE_RATE * 2)
        {
            return Err(
                "raw audio needs 16-bit mono samples at 16 kHz and at most 20 minutes".into(),
            );
        }
        Ok(())
    }

    pub fn check_attachment(&self, media: &Media) -> Result<(), String> {
        if let Some(kind) = media.recording_kind() {
            return check(self, kind, media);
        }
        self.check_image(media)
    }
}

fn check(model: &Model, kind: Kind, media: &Media) -> Result<(), String> {
    let Media::Recording(file) = media else {
        return Err(format!("{} requires file data", kind.name()));
    };
    model.check_recording(kind, file.mime_type(), file.len())
}

pub(crate) fn validate(conversation: &Conversation) -> Result<(), Error> {
    validate_for(&conversation.model, conversation)
}

/// Checks the resolved model, including any catalog information from the client.
pub(crate) fn validate_for(model: &Model, conversation: &Conversation) -> Result<(), Error> {
    for message in &conversation.messages {
        for content in &message.content {
            let (kind, media) = match content {
                Content::Audio(media) => (Kind::Audio, media),
                Content::Video(media) => (Kind::Video, media),
                Content::ToolResult(result) => {
                    if result
                        .images
                        .iter()
                        .any(|part| part.image.recording_kind().is_some())
                    {
                        return Err(Error::InvalidRequest(
                            "Send audio and video as user content after the tool results, not in ToolResult.images.".into(),
                        ));
                    }
                    continue;
                }
                Content::Image(media) if media.recording_kind().is_some() => {
                    return Err(Error::InvalidRequest(
                        "Use Content::attachment for audio and video.".into(),
                    ));
                }
                _ => continue,
            };
            if message.role != Role::User {
                return Err(Error::InvalidRequest(
                    "Audio and video belong in a user message.".into(),
                ));
            }
            check(model, kind, media).map_err(Error::UnsupportedFeature)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recording_headers_identify_audio_and_video() {
        for bytes in [
            &b"fLaC is an audio format"[..],
            b"hello",
            b"....ftypheic",
            b"....ftypavif",
        ] {
            assert_eq!(Kind::sniff(bytes, "notes.pcm"), None);
        }
        for (head, name, kind, mime) in [
            (&b"fLaC\0"[..], "a.flac", Kind::Audio, "audio/flac"),
            (b"RIFF....WAVE", "a.txt", Kind::Audio, "audio/wav"),
            (b"RIFF....AVI ", "v.txt", Kind::Video, "video/x-msvideo"),
            (b"....ftypisom", "v.txt", Kind::Video, "video/mp4"),
            (b"....ftypqt  ", "v.txt", Kind::Video, "video/quicktime"),
            (b"....ftypM4A ", "a.txt", Kind::Audio, "audio/mp4"),
            (b"....ftypisom", "a.m4a", Kind::Audio, "audio/mp4"),
            (
                b"\x1a\x45\xdf\xa3webmA_OPUS",
                "a.webm",
                Kind::Audio,
                "audio/webm",
            ),
            (
                b"\x1a\x45\xdf\xa3webmA_OPUS V_VP9",
                "v.webm",
                Kind::Video,
                "video/webm",
            ),
            (
                b"\x1a\x45\xdf\xa3matroska",
                "v.mkv",
                Kind::Video,
                "video/x-matroska",
            ),
            (b"ID3\x04\0", "a.txt", Kind::Audio, "audio/mpeg"),
            (b"\xff\xfb", "a.txt", Kind::Audio, "audio/mpeg"),
            (b"OggS\0", "a.txt", Kind::Audio, "audio/ogg"),
            (b"\0\0", "a.PCM", Kind::Audio, "audio/pcm"),
            (b"FORM....AIFF", "a.aif", Kind::Audio, "audio/aiff"),
            (b"FORM....AIFC", "a.aifc", Kind::Audio, "audio/aiff"),
            (b"\xff\xf1\x50\x80", "a.aac", Kind::Audio, "audio/aac"),
            (b"\0\0\x01\xba", "b.mpg", Kind::Video, "video/mpeg"),
            (b"\0\0\x01\xb3", "b.mpeg", Kind::Video, "video/mpeg"),
            (b"FLV\x01", "b.flv", Kind::Video, "video/x-flv"),
            (b"....ftyp3gp4", "b.3gp", Kind::Video, "video/3gpp"),
            (
                b"\x30\x26\xb2\x75\x8e\x66\xcf\x11\xa6\xd9\x00\xaa\x00\x62\xce\x6c",
                "b.WMV",
                Kind::Video,
                "video/wmv",
            ),
        ] {
            assert_eq!(Kind::sniff(head, name), Some((kind, mime)), "{name}");
        }
    }

    #[test]
    fn recording_refusals_identify_the_cli_and_kind() {
        for (model, cli) in [
            (
                Model::antigravity(Model::google_gemini_4_neon()),
                "Antigravity",
            ),
            (
                Model::claude_code(Model::anthropic_claude_opus_5_5()),
                "Claude Code",
            ),
        ] {
            for (kind, mime) in [(Kind::Video, "video/mp4"), (Kind::Audio, "audio/wav")] {
                let refusal = model.check_recording(kind, mime, 1).unwrap_err();
                for expected in [cli, &model.id, kind.name(), "Gemini 4 Neon"] {
                    assert!(refusal.contains(expected), "{refusal}");
                }
            }
        }
    }

    #[test]
    fn hosted_reads_only_accept_video_containers_that_return_frames() {
        let astra = Model::openai_gpt_6_3_astra();
        for (mime, ext) in [
            ("video/mp4", "mp4"),
            ("video/quicktime", "mov"),
            ("video/x-matroska", "mkv"),
            ("video/webm", "webm"),
        ] {
            astra.check_recording(Kind::Video, mime, 123).unwrap();
            assert_eq!(extension(mime), Some(ext));
        }
        for mime in ["video/x-msvideo", "video/avi"] {
            let reason = astra.check_recording(Kind::Video, mime, 123).unwrap_err();
            assert!(reason.contains("AVI") && reason.contains("MP4"), "{reason}");
            assert_eq!(extension(mime), None);
            Model::google_gemini_4_neon()
                .check_recording(Kind::Video, mime, 123)
                .unwrap();
        }
    }

    #[test]
    fn recording_formats_and_limits_follow_the_provider() {
        let gemini = Model::google_gemini_4_carbon();
        let astra = Model::openai_gpt_6_3_astra();
        for (kind, mime) in [(Kind::Video, "video/mp4"), (Kind::Audio, "audio/flac")] {
            gemini.check_recording(kind, mime, 2_000_000_000).unwrap();
            for bytes in [0, 2_000_000_001] {
                let refusal = gemini.check_recording(kind, mime, bytes).unwrap_err();
                assert!(refusal.contains(&bytes.to_string()), "{refusal}");
            }
        }
        assert!(astra.check_recording(Kind::Audio, "audio/flac", 8).is_err());
        for (kind, mime) in [
            (Kind::Audio, "audio/pcm"),
            (Kind::Video, "video/x-matroska"),
        ] {
            astra.check_recording(kind, mime, 8).unwrap();
            let refusal = gemini.check_recording(kind, mime, 8).unwrap_err();
            assert!(refusal.contains(mime), "{refusal}");
        }
        assert!(astra.check_recording(Kind::Audio, "audio/pcm", 3).is_err());
        assert!(gemini.check_recording(Kind::Audio, "video/mp4", 1).is_err());
    }

    #[test]
    fn recordings_cannot_be_tool_result_images() {
        let mut conversation = Conversation::new(Model::google_gemini_4_neon());
        let media = Media::Recording(crate::Recording::from_bytes(b"clip", "video/mp4").unwrap());
        let result = crate::ToolResult::new(None, "read", "ok")
            .with_images(vec![crate::ToolResultImage::new("clip", media)]);
        conversation.add_user_message_with_contents(vec![Content::ToolResult(result)]);
        assert!(matches!(
            validate(&conversation),
            Err(Error::InvalidRequest(_))
        ));
    }

    #[test]
    fn only_capable_models_take_recordings() {
        let astra = Model::openai_gpt_6_3_astra();
        let mut wrong_provider = astra.clone();
        wrong_provider.provider = Provider::Anthropic;
        for (mime, kind) in [("audio/mpeg", Kind::Audio), ("video/mp4", Kind::Video)] {
            let part = Content::attachment(Media::Recording(
                crate::Recording::from_bytes(b"sample", mime).unwrap(),
            ));
            let encoded = serde_json::to_string(&part).unwrap();
            assert_eq!(serde_json::from_str::<Content>(&encoded).unwrap(), part);
            for model in [
                Model::openai_gpt_6_2_astra(),
                wrong_provider.clone(),
                astra.clone(),
            ] {
                let mut conversation = Conversation::new(model);
                conversation.add_user_message_with_contents(vec![part.clone()]);
                if conversation.model.provider == Provider::OpenAI
                    && conversation.model.id == astra.id
                {
                    validate(&conversation).unwrap();
                } else {
                    let error = validate(&conversation).unwrap_err().to_string();
                    assert!(error.contains(kind.name()), "{error}");
                }
            }
            let limit = match kind {
                Kind::Video => MAX_VIDEO_BYTES,
                Kind::Audio => (MAX_AUDIO_URL_BYTES - "data:audio/mpeg;base64,".len()) / 4 * 3,
            };
            astra.check_recording(kind, mime, limit).unwrap();
            assert!(astra.check_recording(kind, mime, limit + 1).is_err());
        }
    }
}
