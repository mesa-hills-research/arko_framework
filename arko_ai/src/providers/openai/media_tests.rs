use super::*;
use crate::{CodexAuthFile, Media, Model, Recording, ToolConfig, ToolDefinition};
use serde_json::json;

fn config() -> GenerationConfig {
    GenerationConfig::default().with_tool_config(ToolConfig::new(vec![ToolDefinition::new(
        "lookup",
        "Look up a place.",
        json!({"type":"object", "properties":{"place":{"type":"string"}}}),
    )]))
}

use super::oauth_recovery_tests::{api_key_client, client, completed_response};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn exchange(
    listener: &tokio::net::TcpListener,
    path: &str,
    response: &str,
) -> (String, String) {
    let (mut socket, _) = listener.accept().await.unwrap();
    let mut request = Vec::new();
    loop {
        let mut chunk = [0; 4096];
        let n = socket.read(&mut chunk).await.unwrap();
        assert_ne!(n, 0);
        request.extend_from_slice(&chunk[..n]);
        let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n") else {
            continue;
        };
        let head = String::from_utf8_lossy(&request[..end]).to_lowercase();
        let len = head
            .lines()
            .find_map(|s| s.strip_prefix("content-length: "))
            .unwrap()
            .parse::<usize>()
            .unwrap();
        if request.len() < end + 4 + len {
            continue;
        }
        assert!(head.starts_with(&format!("{path} http/1.1")), "{head}");
        let content = if response.starts_with("data:") {
            "text/event-stream"
        } else {
            "application/json"
        };
        let reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {content}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",
            response.len()
        );
        socket.write_all(reply.as_bytes()).await.unwrap();
        return (
            head,
            String::from_utf8(request[end + 4..].to_vec()).unwrap(),
        );
    }
}

fn recording(bytes: &[u8], mime: &str) -> Content {
    Content::attachment(Media::Recording(
        Recording::from_bytes(bytes, mime).unwrap(),
    ))
}

fn response() -> Value {
    let mut reply = completed_response();
    reply["model"] = json!("gpt-6.3-astra");
    reply
}

fn reads() -> Value {
    json!([
        {"type":"video_metadata_call", "id":"v1", "call_id":"meta", "execution":"server", "file_id":"video1"},
        {"type":"video_metadata_call_output", "call_id":"meta", "execution":"server", "output":{"duration_seconds":4}},
        {"type":"video_read_call", "id":"v2", "call_id":"read", "execution":"server", "file_id":"video1", "compression":0.05,"status":"completed", "modalities":["frames"], "start_seconds":0,"end_seconds":1},
        {"type":"video_read_call_output", "call_id":"read", "execution":"server", "status":"completed", "output":{"frames":[{"timestamp_seconds":0, "image_url":"data:image/png;base64,QUJD"}]}}
    ])
}

#[tokio::test]
async fn api_uploads_once_and_replays_video_reads() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let root = format!("http://{}/v1", listener.local_addr().unwrap());
    let client = api_key_client(&root);
    let server = tokio::spawn(async move {
        let (headers, body) = exchange(&listener, "post /v1/files", r#"{"id":"video1"}"#).await;
        assert!(headers.contains("authorization: bearer synthetic-key"));
        assert!(headers.contains("multipart/form-data; boundary="));
        assert!(body.contains("name=\"purpose\"\r\n\r\nuser_data\r\n"));
        assert!(body.contains("name=\"expires_after[seconds]\"\r\n\r\n86400\r\n"));
        assert!(
            body.contains("filename=\"recording.mp4\"\r\nContent-Type: video/mp4\r\n\r\nvideo\r\n")
        );
        let mut reply = response();
        reply["output"]
            .as_array_mut()
            .unwrap()
            .splice(0..0, reads().as_array().unwrap().clone());
        for turn in 0..2 {
            let (_, body) = exchange(&listener, "post /v1/responses", &reply.to_string()).await;
            let body = serde_json::from_str::<Value>(&body).unwrap();
            assert_eq!(body["store"], false);
            let parts = &body["input"][0]["content"];
            assert_eq!(
                parts[0],
                json!({"type":"input_video_reference","file_id":"video1","execution":"server"})
            );
            assert_eq!(
                parts[1],
                json!({"type":"input_audio","audio_url":"data:audio/mpeg;base64,YXVkaW8="})
            );
            assert_eq!(
                body["tools"],
                json!([{"type":"video_read","execution":"server"}])
            );
            if turn == 1 {
                assert_eq!(
                    &body["input"].as_array().unwrap()[1..5],
                    reads().as_array().unwrap()
                );
            }
        }
    });
    let mut conversation = Conversation::new(Model::openai_gpt_6_3_astra());
    conversation.add_user_message_with_contents(vec![
        recording(b"video", "video/mp4"),
        recording(b"audio", "audio/mpeg"),
        Content::Text("Describe both.".into()),
    ]);
    let config = GenerationConfig::default();
    let first = client.generate_text(&conversation, &config).await.unwrap();
    assert_eq!(first.text(), "ok");
    assert!(first.message.tool_calls.is_empty());
    conversation
        .add_assistant_message_from_response(first)
        .add_user_message("What happens next?");
    client.generate_text(&conversation, &config).await.unwrap();
    server.await.unwrap();
}

#[tokio::test]
async fn chatgpt_sends_inline_audio_with_function_tools() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = client(&format!(
        "http://{}/backend-api/codex",
        listener.local_addr().unwrap()
    ));
    let server = tokio::spawn(async move {
        let sse = format!(
            "data: {}\n\n",
            json!({"type":"response.completed", "response":response()})
        );
        let (headers, body) = exchange(&listener, "post /backend-api/codex/responses", &sse).await;
        assert!(headers.contains("chatgpt-account-id: synthetic-account"));
        assert!(headers.contains("authorization: bearer "));
        let body = serde_json::from_str::<Value>(&body).unwrap();
        assert_eq!(
            body["input"][0]["content"][0],
            json!({"type":"input_audio","audio_url":"data:audio/mpeg;base64,YXVkaW8="})
        );
        assert_eq!(body["tools"][0]["type"], "function");
        assert_eq!(body["tools"].as_array().unwrap().len(), 1);
    });
    let mut conversation = Conversation::new(Model::openai_gpt_6_3_astra());
    conversation.add_user_message_with_contents(vec![recording(b"audio", "audio/mpeg")]);
    client
        .generate_text(&conversation, &config())
        .await
        .unwrap();
    server.await.unwrap();
}

#[test]
fn video_is_refused_on_the_login_and_with_function_tools() {
    let client = OpenAIClient::new("example");
    let mut conversation = Conversation::new(Model::openai_gpt_6_3_astra());
    conversation.add_user_message_with_contents(vec![recording(b"video", "video/mp4")]);
    for (options, login) in [(GenerationConfig::default(), true), (config(), false)] {
        assert!(matches!(
            client.build_request(&conversation, &options, login),
            Err(Error::UnsupportedFeature(_))
        ));
    }
}

pub(super) fn tone() -> Vec<u8> {
    let mut wav = Vec::new();
    let samples = 48000u32;
    wav.extend(b"RIFF");
    wav.extend((36 + samples * 2).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend([1, 0, 1, 0]);
    wav.extend(16000u32.to_le_bytes());
    wav.extend(32000u32.to_le_bytes());
    wav.extend([2, 0, 16, 0]);
    wav.extend(b"data");
    wav.extend((samples * 2).to_le_bytes());
    for sample in 0..samples {
        let hz = [330., 660., 990.][sample as usize / 16000];
        let wave = (std::f64::consts::TAU * hz * f64::from(sample) / 16000.).sin();
        wav.extend(((wave * 10000.) as i16).to_le_bytes());
    }
    wav
}

#[tokio::test]
#[ignore = "uses the local Codex login and sends three tones to ChatGPT"]
async fn chatgpt_hears_a_clip() {
    let login = CodexAuthFile::load_default().expect("Codex login");
    let client = login.openai_client().expect("ChatGPT credentials");
    assert!(client.is_chatgpt_oauth().await);
    let mut conversation = Conversation::new(Model::openai_gpt_6_3_astra());
    conversation.add_user_message_with_contents(vec![
        recording(&tone(), "audio/wav"),
        Content::Text(
            "What do you hear? How many sounds, and how does the pitch change? One short sentence."
                .into(),
        ),
    ]);
    let reply = client
        .generate_text(&conversation, &config())
        .await
        .unwrap();
    println!("{}", reply.text());
}
