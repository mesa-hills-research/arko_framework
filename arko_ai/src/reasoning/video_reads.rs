//! Store the frames and audio of hosted video reads once across task versions.
//! Requests and conversations without an image store keep the original data URLs.

use crate::image_store;
use serde::de::Error as _;
use serde::ser::{Error as _, SerializeSeq};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Value, json};
use std::collections::HashSet;

// Borrow the original strings when saving. Snapshot fingerprints use their
// addresses, and a single read can contain many megabytes of frames.
fn map_urls(
    value: &Value,
    replace: &impl Fn(&Value) -> Result<Value, String>,
) -> Result<Value, String> {
    match value {
        Value::Object(fields) => {
            let mut result = serde_json::Map::with_capacity(fields.len());
            for (key, value) in fields {
                let mapped = match key.as_str() {
                    "image_url" | "audio_url" => replace(value)?,
                    _ => map_urls(value, replace)?,
                };
                result.insert(key.clone(), mapped);
            }
            Ok(Value::Object(result))
        }
        Value::Array(values) => values.iter().map(|v| map_urls(v, replace)).collect(),
        _ => Ok(value.clone()),
    }
}

pub(super) fn serialize<S: Serializer>(items: &[Value], serializer: S) -> Result<S::Ok, S::Error> {
    let Some(store) = image_store::current() else {
        return items.serialize(serializer);
    };
    let mut seq = serializer.serialize_seq(Some(items.len()))?;
    for item in items {
        if item["type"] == "video_read_call_output" {
            let saved = map_urls(item, &|url| {
                let Some((mime_type, data)) = url
                    .as_str()
                    .and_then(|s| s.strip_prefix("data:"))
                    .and_then(|s| s.split_once(";base64,"))
                else {
                    return Ok(url.clone());
                };
                let stored = store.save(data, mime_type)?;
                Ok(json!({"arko_data_url":stored, "mime_type":mime_type}))
            })
            .map_err(S::Error::custom)?;
            seq.serialize_element(&saved)?;
        } else {
            seq.serialize_element(item)?;
        }
    }
    seq.end()
}

pub(super) fn deserialize<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<Value>, D::Error> {
    let mut items = Vec::<Value>::deserialize(deserializer)?;
    let store = image_store::current();
    let mut missing = HashSet::new();
    for item in &mut items {
        if item["type"] != "video_read_call_output" {
            continue;
        }
        let restored = map_urls(item, &|url| {
            let Some(reference) = url["arko_data_url"].as_str() else {
                return Ok(url.clone());
            };
            let store = store.as_ref().ok_or_else(|| format!(
                "Video data '{reference}' is saved outside this JSON, and no image store is set to read it."
            ))?;
            let mime_type = url["mime_type"]
                .as_str()
                .ok_or("Missing video data type.")?;
            let data = store.load(reference, mime_type)?;
            Ok(Value::String(format!("data:{mime_type};base64,{data}")))
        });
        match restored {
            Ok(restored) => *item = restored,
            Err(error) if store.is_none() => return Err(D::Error::custom(error)),
            Err(error) => {
                log::warn!("Skipping a video read. {error}");
                missing.insert(item["call_id"].as_str().unwrap_or_default().to_owned());
            }
        }
    }
    // A missing file costs just the affected read. OpenAI requires its call
    // and output to appear together, so omit both.
    if !missing.is_empty() {
        items.retain(|item| {
            !matches!(
                item["type"].as_str(),
                Some("video_read_call" | "video_read_call_output")
            ) || !missing.contains(item["call_id"].as_str().unwrap_or_default())
        });
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_store::{ImageStore, with_image_store};
    use crate::reasoning::ReasoningArtifact;
    use std::sync::Arc;

    struct Missing;

    impl ImageStore for Missing {
        fn save(&self, data: &str, mime_type: &str) -> Result<String, String> {
            assert_eq!((data, mime_type), ("YWJj", "image/png"));
            Ok("frame.png".to_owned())
        }

        fn load(&self, name: &str, mime_type: &str) -> Result<String, String> {
            assert_eq!((name, mime_type), ("frame.png", "image/png"));
            Err("Missing frame".to_owned())
        }
    }

    #[test]
    fn inline_replay_still_loads_and_a_missing_file_only_costs_its_read() {
        let kept = vec![
            json!({"type":"video_metadata_call", "call_id":"same"}),
            json!({"type":"video_metadata_call_output", "call_id":"same"}),
            json!({"type":"video_read_call", "call_id":"other"}),
            json!({"type":"video_read_call_output", "call_id":"other", "output":{
                "frames":[{"image_url":"https://example.org/frame.png"}],
                "audio":{"audio_url":"https://example.org/audio.wav"}
            }}),
            json!({"type":"message", "image_url":"data:image/png;base64,keep"}),
        ];
        let mut items = kept.clone();
        items.extend([
            json!({"type":"video_read_call", "call_id":"same"}),
            json!({"type":"video_read_call_output", "call_id":"same", "output":{
                "frames":[{"image_url":"data:image/png;base64,YWJj"}]
            }}),
        ]);
        let inline = json!({"OpenAIOutputItems":{"items":items}});
        let artifact = ReasoningArtifact::OpenAIOutputItems { items };
        assert_eq!(serde_json::to_value(&artifact).unwrap(), inline);
        let saved = with_image_store(Arc::new(Missing), || {
            assert_eq!(
                serde_json::from_value::<ReasoningArtifact>(inline).unwrap(),
                artifact
            );
            serde_json::to_value(&artifact).unwrap()
        });
        let error = serde_json::from_value::<ReasoningArtifact>(saved.clone()).unwrap_err();
        assert!(error.to_string().contains("no image store"), "{error}");
        let restored: ReasoningArtifact =
            with_image_store(Arc::new(Missing), || serde_json::from_value(saved).unwrap());
        assert_eq!(
            restored,
            ReasoningArtifact::OpenAIOutputItems { items: kept }
        );
    }
}
