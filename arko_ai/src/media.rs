//! Audio and video attachments for the Responses API.
//! <https://developers.openai.com/api/docs/guides/audio-understanding>
//! <https://developers.openai.com/api/docs/guides/tools-video-understanding>

use crate::{Content, Conversation, Error, Media, Model, Role};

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
        if at(4, b"ftyp") {
            return match head.get(8..12).unwrap_or_default() {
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
        ext("pcm").then_some((Self::Audio, "audio/pcm"))
    }
}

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
        "video/x-msvideo" => "avi",
        _ => return None,
    })
}

impl Media {
    pub fn recording_kind(&self) -> Option<Kind> {
        match self {
            Self::Base64 { mime_type, .. } if mime_type.starts_with("video/") => Some(Kind::Video),
            Self::Base64 { mime_type, .. } if mime_type.starts_with("audio/") => Some(Kind::Audio),
            _ => None,
        }
    }
}

impl Model {
    /// Checks support and the original file's size before encoding it.
    pub fn check_recording(&self, kind: Kind, mime: &str, bytes: usize) -> Result<(), String> {
        let supported = match kind {
            Kind::Audio => self.supports_audio_input(),
            Kind::Video => self.supports_video_input(),
        };
        let name = kind.name();
        if !supported {
            return Err(format!(
                "model '{}' doesn't take {name}. Try GPT-6.3 Astra",
                self.id
            ));
        }
        if !mime.starts_with(name) || extension(mime).is_none() {
            return Err(format!("{mime} isn't a supported {name} format"));
        }
        if bytes == 0 || bytes > kind.max_bytes() {
            return Err(format!(
                "{name} must be nonempty and at most {} MiB",
                kind.max_bytes() >> 20
            ));
        }
        if mime == "audio/pcm"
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
    let Media::Base64 { data, mime_type } = media else {
        return Err(format!("{} requires file data", kind.name()));
    };
    let padding = usize::from(data.ends_with('=')) + usize::from(data.ends_with("=="));
    model.check_recording(
        kind,
        mime_type,
        (data.len() / 4 * 3).saturating_sub(padding),
    )
}

pub(crate) fn validate(conversation: &Conversation) -> Result<(), Error> {
    let model = &conversation.model;
    for message in &conversation.messages {
        for content in &message.content {
            let (kind, media) = match content {
                Content::Audio(media) => (Kind::Audio, media),
                Content::Video(media) => (Kind::Video, media),
                Content::ToolResult(result) => {
                    for part in &result.images {
                        if let Some(kind) = part.image.recording_kind() {
                            check(model, kind, &part.image).map_err(Error::UnsupportedFeature)?;
                        }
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
    use crate::Provider;

    #[test]
    fn only_capable_models_take_recordings() {
        let astra = Model::openai_gpt_6_3_astra();
        let mut wrong_provider = astra.clone();
        wrong_provider.provider = Provider::Anthropic;
        for (mime, kind) in [("audio/mpeg", Kind::Audio), ("video/mp4", Kind::Video)] {
            let part = Content::attachment(Media::from_bytes(b"sample", mime));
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
                    assert!(
                        error.contains(kind.name()) && error.contains("Astra"),
                        "{error}"
                    );
                }
            }
            astra.check_recording(kind, mime, kind.max_bytes()).unwrap();
            assert!(
                astra
                    .check_recording(kind, mime, kind.max_bytes() + 1)
                    .is_err()
            );
        }
    }
}
