//! The runtime against a local OpenAI-compatible server on a real clock (a
//! paused clock doesn't mix well with real sockets), covering stream idle timeouts
//! and failed requests.

use super::*;
use crate::agent_config::{AgentLLMConfig, LLMRetryConfig};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// How the server answers one request.
enum Answer {
    /// A response head and a comment, then nothing while the connection
    /// stays open.
    Stall,
    /// A response that calls `complete_task`.
    Complete,
    /// A whole (not streamed) response of text, with cache reads.
    Text,
    /// A 400 refusing the request's output limit.
    RefuseCap,
    /// A 503, which the runtime retries.
    Unavailable,
    /// A response that calls a tool the agent doesn't have.
    Call,
}

/// Serves `answers` to consecutive requests and returns the base URL and the
/// request bodies received.
async fn serve(answers: Vec<Answer>) -> (String, Arc<std::sync::Mutex<Vec<Value>>>) {
    serve_calling(answers, |_| {}).await
}

/// [`serve`], calling `received` with each request's number, from 0, before
/// it is answered.
async fn serve_calling(
    answers: Vec<Answer>,
    received_call: impl Fn(usize) + Send + 'static,
) -> (String, Arc<std::sync::Mutex<Vec<Value>>>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let bodies = Arc::new(std::sync::Mutex::new(Vec::new()));
    let received = bodies.clone();
    tokio::spawn(async move {
        let mut stalled = Vec::new();
        for answer in answers {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            let body = loop {
                let mut chunk = [0; 16384];
                let n = socket.read(&mut chunk).await.unwrap();
                assert!(n > 0, "connection closed before the request was complete");
                request.extend_from_slice(&chunk[..n]);
                let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n") else {
                    continue;
                };
                let head = String::from_utf8_lossy(&request[..end]).to_ascii_lowercase();
                let length: usize = head
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length:"))
                    .map_or(0, |value| value.trim().parse().unwrap());
                if request.len() >= end + 4 + length {
                    break request[end + 4..end + 4 + length].to_vec();
                }
            };
            let number = {
                let mut received = received.lock().unwrap();
                received.push(serde_json::from_slice(&body).unwrap());
                received.len() - 1
            };
            received_call(number);
            if let Answer::Unavailable = answer {
                let error = r#"{"error":{"message":"Service unavailable","type":"server_error"}}"#;
                let reply = format!(
                    "HTTP/1.1 503 Service Unavailable\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{error}",
                    error.len()
                );
                socket.write_all(reply.as_bytes()).await.unwrap();
                continue;
            }
            if let Answer::RefuseCap = answer {
                let error = serde_json::json!({"error": {
                    "message": "Invalid 'max_output_tokens': integer below minimum value.",
                    "type": "invalid_request_error", "param": "max_output_tokens",
                    "code": "integer_below_min_value",
                }})
                .to_string();
                let reply = format!(
                    "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{error}",
                    error.len()
                );
                socket.write_all(reply.as_bytes()).await.unwrap();
                continue;
            }
            if let Answer::Text = answer {
                let message = serde_json::json!({
                    "type": "message", "id": "msg_1", "status": "completed", "role": "assistant",
                    "content": [{"type": "output_text", "text": "ok", "annotations": []}],
                });
                let response = serde_json::json!({
                    "id": "resp_1", "object": "response", "created_at": 0,
                    "status": "completed", "model": "gpt-5.6-luna", "output": [message],
                    "usage": {"input_tokens": 1200, "input_tokens_details": {"cached_tokens": 1100},
                              "output_tokens": 1},
                })
                .to_string();
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",
                    response.len()
                );
                socket.write_all(reply.as_bytes()).await.unwrap();
                continue;
            }
            let head =
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
            socket.write_all(head.as_bytes()).await.unwrap();
            match answer {
                Answer::Stall => {
                    socket.write_all(b": thinking\n\n").await.unwrap();
                    stalled.push(socket);
                }
                Answer::Text | Answer::RefuseCap | Answer::Unavailable => {
                    unreachable!("answered above")
                }
                Answer::Complete | Answer::Call => {
                    let (name, arguments) = match answer {
                        Answer::Call => ("probe", "{}"),
                        _ => ("complete_task", "{\"summary\":\"done\"}"),
                    };
                    let call = serde_json::json!({
                        "type": "function_call", "id": "fc_1", "call_id": "call_1",
                        "name": name, "arguments": arguments,
                        "status": "completed"
                    });
                    let response = serde_json::json!({
                        "id": "resp_1", "object": "response", "created_at": 0,
                        "status": "completed", "model": "gpt-5.6-luna", "output": [call],
                        "usage": {"input_tokens": 1, "output_tokens": 1},
                    });
                    let events = format!(
                        "data: {}\n\ndata: {}\n\n",
                        serde_json::json!({"type": "response.output_item.done", "output_index": 0, "item": call}),
                        serde_json::json!({"type": "response.completed", "response": response})
                    );
                    socket.write_all(events.as_bytes()).await.unwrap();
                }
            }
        }
        // Stalled connections stay open until the test ends.
        std::future::pending::<()>().await;
        drop(stalled);
    });
    (url, bodies)
}

fn agent(
    url: &str,
    retry: LLMRetryConfig,
) -> (
    AgentLoop,
    mpsc::Receiver<AgentEvent>,
    mpsc::Sender<UserCommand>,
) {
    let mut config = AgentConfig::builder(
        "network".into(),
        "Network".into(),
        AgentLLMConfig {
            model: ai::Model::openai_gpt_5_6_luna(),
            generation_config: Default::default(),
        },
    )
    .role_description("test".into())
    .instructions("test".into())
    .llm_retry_config(retry)
    .build()
    .unwrap();
    config.tool_config.default_auto_approve_tool_use = true;
    let task = Task::new(config, "Finish.".into(), std::env::temp_dir(), None);
    let client = ai::LLMClient::new()
        .with_openai_client(ai::providers::openai::OpenAIClient::new("test").with_base_url(url));
    let (events, receiver) = mpsc::channel(200);
    let (sender, commands) = mpsc::channel(10);
    let agent = AgentLoop::new(
        task,
        Arc::new(client),
        Arc::new(ToolRegistry::new()),
        events,
        commands,
        None,
        true,
        None,
        None,
        None,
    );
    (agent, receiver, sender)
}

/// The opt-in stream idle timeout reaches the agent's requests. A stream
/// that goes quiet is cut off and sent again, instead of waiting forever.
#[tokio::test]
async fn a_stream_idle_timeout_cuts_a_quiet_stream_off_and_it_is_sent_again() {
    let (url, bodies) = serve(vec![Answer::Stall, Answer::Complete]).await;
    let (agent, mut events, _commands) = agent(
        &url,
        LLMRetryConfig {
            initial_delay_ms: 1,
            jitter: false,
            stream_idle_timeout_ms: Some(300),
            ..LLMRetryConfig::default()
        },
    );
    let task = timeout(Duration::from_secs(20), agent.run())
        .await
        .expect("a quiet stream is cut off")
        .unwrap();
    assert!(
        matches!(task.current_state, TaskState::Completed { ref summary } if summary == "done"),
        "{:?}",
        task.current_state
    );
    // The request was sent again unchanged, without a note about the cut.
    let bodies = bodies.lock().unwrap();
    assert_eq!(bodies.len(), 2);
    assert_eq!(bodies[0]["input"], bodies[1]["input"]);
    assert!(task.runtime_messages.is_empty());
    let mut truncated = false;
    while let Ok(event) = events.try_recv() {
        if let AgentEvent::ErrorEncountered { error_message, .. } = event {
            truncated |= error_message.contains("stream idle timeout");
        }
    }
    assert!(truncated, "the cut is reported as a truncated stream");
}

/// Without a timeout (the default) a quiet stream is waited for.
#[tokio::test]
async fn without_a_stream_idle_timeout_a_quiet_stream_is_waited_for() {
    let (url, _bodies) = serve(vec![Answer::Stall]).await;
    let (agent, _events, _commands) = agent(&url, LLMRetryConfig::default());
    assert!(
        timeout(Duration::from_secs(2), agent.run()).await.is_err(),
        "the request is still waiting"
    );
}

/// A cache refresh sends the task's next request (its system prompt, tools,
/// conversation, and cache key) with a short ping after it and OpenAI's
/// smallest output limit, and returns the request's usage.
#[tokio::test]
async fn a_cache_refresh_sends_the_next_request_with_a_ping() {
    let (url, bodies) = serve(vec![Answer::Text]).await;
    let (mut agent, _events, _commands) = agent(&url, LLMRetryConfig::default());
    agent.task.conversation.system_message = Some("You are a test agent.".into());
    agent.task.conversation.add_user_message("Finish.");
    agent.task.conversation.add_assistant_message("Done.");
    agent.task.set_state(TaskState::Completed {
        summary: "Done.".into(),
    });
    let key = agent.task.conversation.prompt_cache_key.clone();
    let refresh = agent.refresh_prompt_cache().await.unwrap();
    assert!(!refresh.resent_last_request);
    assert_eq!(refresh.output_cap, Some(16));
    let usage = refresh.usage;
    assert_eq!(usage.input_tokens, 1200);
    assert_eq!(usage.cached_tokens, Some(1100));
    let body = bodies.lock().unwrap()[0].clone();
    assert_eq!(body["instructions"], "You are a test agent.");
    assert_eq!(body["max_output_tokens"], 16);
    assert_eq!(body["prompt_cache_key"].as_str(), Some(key.as_str()));
    assert_eq!(body["tools"][0]["name"], "complete_task");
    let input = body["input"].as_array().unwrap();
    assert_eq!(input.len(), 3);
    assert_eq!(input[2]["content"], crate::runtime::CACHE_PING);
}

/// Where a request can't keep the cache warm, nothing is sent.
#[tokio::test]
async fn a_cache_refresh_is_refused_where_it_can_t_help() {
    let unsupported = |agent: AgentLoop| async move {
        match agent.refresh_prompt_cache().await {
            Err(ArkoAgentsError::LLM(ai::Error::UnsupportedFeature(reason))) => reason,
            other => panic!("{other:?}"),
        }
    };
    let (fresh, _events, _commands) = agent("http://127.0.0.1:9", LLMRetryConfig::default());
    assert!(unsupported(fresh).await.contains("no request"));

    let (mut gemini, _events, _commands) = agent("http://127.0.0.1:9", LLMRetryConfig::default());
    gemini.task.conversation.system_message = Some("prompt".into());
    gemini.task.conversation.add_user_message("Finish.");
    gemini.task.conversation.model =
        ai::Model::get(ai::Provider::Google, "gemini-3.5-flash").unwrap();
    gemini.task.agent_config.llm_config.model = gemini.task.conversation.model.clone();
    assert!(unsupported(gemini).await.contains("can't be kept warm"));

    // OpenRouter derives Claude's thinking budget from the output limit.
    let (mut openrouter, _events, _commands) =
        agent("http://127.0.0.1:9", LLMRetryConfig::default());
    openrouter.task.conversation.system_message = Some("prompt".into());
    openrouter.task.conversation.add_user_message("Finish.");
    openrouter.task.conversation.model = ai::Model::openrouter("anthropic/claude-sonnet-5");
    let llm = &mut openrouter.task.agent_config.llm_config;
    llm.model = openrouter.task.conversation.model.clone();
    llm.generation_config.reasoning = Some(ai::ReasoningConfig::openrouter_effort(
        ai::ReasoningEffort::High,
    ));
    assert!(
        unsupported(openrouter)
            .await
            .contains("change the thinking parameters")
    );
}

/// A provider that refuses the output limit gets the request once more
/// with a larger one, and the refresh says so.
#[tokio::test]
async fn a_refused_output_limit_is_raised_once_and_reported() {
    let (url, bodies) = serve(vec![Answer::RefuseCap, Answer::Text]).await;
    let (mut agent, _events, _commands) = agent(&url, LLMRetryConfig::default());
    agent.task.conversation.system_message = Some("You are a test agent.".into());
    agent.task.conversation.add_user_message("Finish.");
    agent.task.conversation.add_assistant_message("Done.");
    let refresh = agent.refresh_prompt_cache().await.unwrap();
    assert_eq!(refresh.output_cap, Some(1_024));
    let refused = refresh.refused_cap.unwrap();
    assert!(refused.contains("max_output_tokens"), "{refused}");
    assert_eq!(refresh.usage.cached_tokens, Some(1100));
    let bodies = bodies.lock().unwrap().clone();
    assert_eq!(bodies[0]["max_output_tokens"], 16);
    assert_eq!(bodies[1]["max_output_tokens"], 1_024);
    assert_eq!(bodies[1]["input"], bodies[0]["input"]);
}

/// Serves an Anthropic-style API. A streamed request gets a response that
/// calls `complete_task`, a whole one a one-word reply read from the cache.
/// Returns the base URL and the request bodies received.
async fn serve_anthropic(requests: usize) -> (String, Arc<std::sync::Mutex<Vec<Value>>>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let bodies = Arc::new(std::sync::Mutex::new(Vec::new()));
    let received = bodies.clone();
    tokio::spawn(async move {
        for _ in 0..requests {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            let body: Value = loop {
                let mut chunk = [0; 16384];
                let n = socket.read(&mut chunk).await.unwrap();
                request.extend_from_slice(&chunk[..n]);
                let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n") else {
                    continue;
                };
                let head = String::from_utf8_lossy(&request[..end]).to_ascii_lowercase();
                let length: usize = head
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length:"))
                    .map_or(0, |value| value.trim().parse().unwrap());
                if request.len() >= end + 4 + length {
                    break serde_json::from_slice(&request[end + 4..end + 4 + length]).unwrap();
                }
            };
            let streamed = body["stream"] == serde_json::json!(true);
            received.lock().unwrap().push(body);
            let reply = if streamed {
                let events = [
                    serde_json::json!({"type": "message_start", "message": {
                        "id": "msg_1", "type": "message", "role": "assistant",
                        "model": "claude-opus-5-5", "content": [], "stop_reason": null,
                        "usage": {"input_tokens": 10, "output_tokens": 1}}}),
                    serde_json::json!({"type": "content_block_start", "index": 0,
                        "content_block": {"type": "tool_use", "id": "toolu_1",
                                          "name": "complete_task", "input": {}}}),
                    serde_json::json!({"type": "content_block_delta", "index": 0,
                        "delta": {"type": "input_json_delta",
                                  "partial_json": "{\"summary\":\"done\"}"}}),
                    serde_json::json!({"type": "content_block_stop", "index": 0}),
                    serde_json::json!({"type": "message_delta",
                        "delta": {"stop_reason": "tool_use"}, "usage": {"output_tokens": 5}}),
                    serde_json::json!({"type": "message_stop"}),
                ];
                let stream: String = events
                    .iter()
                    .map(|event| {
                        format!(
                            "event: {}\ndata: {event}\n\n",
                            event["type"].as_str().unwrap()
                        )
                    })
                    .collect();
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n{stream}"
                )
            } else {
                let message = serde_json::json!({
                    "id": "msg_r", "type": "message", "role": "assistant",
                    "model": "claude-opus-5-5", "content": [{"type": "text", "text": "ok"}],
                    "stop_reason": "max_tokens",
                    "usage": {"input_tokens": 5, "cache_read_input_tokens": 1000,
                              "output_tokens": 1},
                })
                .to_string();
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{message}",
                    message.len()
                )
            };
            socket.write_all(reply.as_bytes()).await.unwrap();
        }
    });
    (url, bodies)
}

/// On Anthropic, a cache refresh sends the next request's prefix as the
/// continuation sends it (system prompt, tools, thinking settings, the
/// top-level cache breakpoint and the conversation), with a one-token
/// output limit and the ping after the conversation.
#[tokio::test]
async fn an_anthropic_cache_refresh_shares_the_continuation_s_prefix() {
    let (url, bodies) = serve_anthropic(2).await;
    let agent_for = |task: Task| {
        let client = ai::LLMClient::new().with_anthropic_client(
            ai::providers::anthropic::AnthropicClient::new("test").with_base_url(&url),
        );
        let (events, receiver) = mpsc::channel(200);
        let (sender, commands) = mpsc::channel(10);
        let agent = AgentLoop::new(
            task,
            Arc::new(client),
            Arc::new(ToolRegistry::new()),
            events,
            commands,
            None,
            true,
            None,
            None,
            None,
        );
        (agent, receiver, sender)
    };
    let (agent, _events, _commands) = agent("http://127.0.0.1:9", LLMRetryConfig::default());
    let mut task = agent.task;
    task.agent_config.llm_config.model = ai::Model::anthropic_claude_opus_5_5();
    task.agent_config.llm_config.generation_config.reasoning =
        Some(ai::ReasoningConfig::AnthropicAdaptive { effort: None });
    task.conversation.model = task.agent_config.llm_config.model.clone();
    // A turn the task has had, under the prompt its runtime writes.
    let (mut first, _events, _commands) = agent_for(task.clone());
    first.write_prompts().unwrap();
    let mut task = first.task;
    task.conversation.add_assistant_message("Done.");
    task.set_state(TaskState::Completed {
        summary: "Done.".into(),
    });

    let (refresher, _events, _commands) = agent_for(task.clone());
    let refresh = refresher.refresh_prompt_cache().await.unwrap();
    assert_eq!(refresh.output_cap, Some(1));
    assert_eq!(refresh.usage.cached_tokens, Some(1000));
    task.prepare_for_resumption_from_completed("Again.".into())
        .unwrap();
    let (next, _events, _commands) = agent_for(task);
    let continued = timeout(Duration::from_secs(10), next.run())
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(
        continued.current_state,
        TaskState::Completed { .. }
    ));

    let bodies = bodies.lock().unwrap().clone();
    let (ping, next) = (&bodies[0], &bodies[1]);
    assert_ne!(ping["stream"], serde_json::json!(true));
    assert_eq!(ping["max_tokens"], 1);
    for key in ["system", "tools", "thinking", "cache_control", "model"] {
        assert_eq!(ping[key], next[key], "{key}");
    }
    assert!(ping["cache_control"].is_object(), "{ping}");
    let (ping_messages, next_messages) = (
        ping["messages"].as_array().unwrap(),
        next["messages"].as_array().unwrap(),
    );
    let shared = ping_messages.len() - 1;
    assert_eq!(ping_messages[..shared], next_messages[..shared]);
    assert!(
        ping_messages[shared]
            .to_string()
            .contains("Reply with the single word ok"),
        "{}",
        ping_messages[shared]
    );
}

/// On the ChatGPT backend, which takes no output limit, a run waiting with
/// calls that have no results yet isn't refreshed, because its last request would
/// have the model write its whole turn again. Nothing is sent.
#[tokio::test]
async fn a_paused_run_on_a_chatgpt_login_is_not_refreshed() {
    let (mut agent, _events, _commands) = agent("http://127.0.0.1:9", LLMRetryConfig::default());
    agent.llm_client =
        Arc::new(ai::LLMClient::new().with_openai_chatgpt_oauth("token", None, "account"));
    agent.task.conversation.system_message = Some("You are a test agent.".into());
    agent.task.conversation.add_user_message("Probe it.");
    let mut call = ai::Message::new_assistant("");
    call.tool_calls
        .push(super::image_tests::call("call_1", "probe"));
    agent.task.conversation.messages.push(call);
    match agent.refresh_prompt_cache().await {
        Err(ArkoAgentsError::LLM(ai::Error::UnsupportedFeature(reason))) => {
            assert!(reason.contains("takes no output limit"), "{reason}")
        }
        other => panic!("{other:?}"),
    }
}

/// A ChatGPT login whose token is about to expire is renewed before the
/// request. The request is announced, and timed, once the renewal is done
/// (here it takes 300 ms), and the task's latest request has that same
/// time, which the prompt cache lasts from.
#[tokio::test]
async fn a_request_is_timed_from_its_send_after_the_token_is_renewed() {
    use base64::Engine as _;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let renewal: Arc<std::sync::Mutex<Option<chrono::DateTime<chrono::Utc>>>> = Arc::default();
    let asked = renewal.clone();
    tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let asked = asked.clone();
            tokio::spawn(async move {
                let mut request = Vec::new();
                let head = loop {
                    let mut chunk = [0; 16384];
                    let n = socket.read(&mut chunk).await.unwrap();
                    request.extend_from_slice(&chunk[..n]);
                    let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n") else {
                        continue;
                    };
                    let head = String::from_utf8_lossy(&request[..end]).to_ascii_lowercase();
                    let length: usize = head
                        .lines()
                        .find_map(|line| line.strip_prefix("content-length:"))
                        .map_or(0, |value| value.trim().parse().unwrap());
                    if request.len() >= end + 4 + length {
                        break head;
                    }
                };
                if head.starts_with("post /token") {
                    *asked.lock().unwrap() = Some(chrono::Utc::now());
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    let body =
                        r#"{"access_token":"renewed-access","refresh_token":"renewed-refresh"}"#;
                    let reply = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    socket.write_all(reply.as_bytes()).await.unwrap();
                    return;
                }
                let call = serde_json::json!({
                    "type": "function_call", "id": "fc_1", "call_id": "call_1",
                    "name": "complete_task", "arguments": "{\"summary\":\"done\"}",
                    "status": "completed"
                });
                let response = serde_json::json!({
                    "id": "resp_1", "object": "response", "created_at": 0,
                    "status": "completed", "model": "gpt-5.6-luna", "output": [call],
                    "usage": {"input_tokens": 1, "output_tokens": 1},
                });
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {}\n\ndata: {}\n\n",
                    serde_json::json!({"type": "response.output_item.done", "output_index": 0, "item": call}),
                    serde_json::json!({"type": "response.completed", "response": response})
                );
                socket.write_all(reply.as_bytes()).await.unwrap();
            });
        }
    });
    // An access token that expires in a minute, inside the refresh margin.
    let expires = chrono::Utc::now().timestamp() + 60;
    let claims =
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(format!(r#"{{"exp":{expires}}}"#));
    let (mut agent, mut events, _commands) = agent(&url, LLMRetryConfig::default());
    agent.llm_client = Arc::new(
        ai::LLMClient::new().with_openai_client(
            ai::providers::openai::OpenAIClient::new_chatgpt_oauth(
                &format!("header.{claims}.signature"),
                Some("refresh"),
                "account",
            )
            .with_base_url(&url)
            .with_oauth_token_url(format!("{url}/token")),
        ),
    );
    let task = tokio::time::timeout(Duration::from_secs(10), agent.run())
        .await
        .unwrap()
        .unwrap();
    assert!(
        matches!(task.current_state, TaskState::Completed { .. }),
        "{:?}",
        task.current_state
    );
    let renewal = renewal.lock().unwrap().expect("the token was renewed");
    let mut sent = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let AgentEvent::ModelRequestStarted { sent_at, .. } = event {
            sent.push(sent_at.unwrap());
        }
    }
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(
        sent[0] - renewal >= chrono::Duration::milliseconds(300),
        "{} after the renewal was asked for",
        sent[0] - renewal
    );
    assert_eq!(task.latest_request.latest().unwrap().sent_at, sent[0]);
}

/// A local server that counts the requests it is sent, and answers none.
async fn counting() -> (String, Arc<std::sync::atomic::AtomicUsize>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = count.clone();
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((socket, _)) = listener.accept().await {
            counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            held.push(socket);
        }
    });
    (url, count)
}

/// `agent`'s model sent by `route`, in its configuration and conversation.
fn routed(agent: &mut AgentLoop, route: ai::OpenAIRoute) {
    let model = agent
        .task
        .conversation
        .model
        .clone()
        .with_openai_route(route);
    agent.task.conversation.model = model.clone();
    agent.task.agent_config.llm_config.model = model;
}

/// An API key beside the ChatGPT login and a login whose token is about to
/// expire, the login being the default.
fn key_beside_an_expiring_login(key_url: &str, login_url: &str) -> ai::LLMClient {
    use base64::Engine as _;
    let expires = chrono::Utc::now().timestamp() + 60;
    let claims =
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(format!(r#"{{"exp":{expires}}}"#));
    ai::LLMClient::new()
        .with_openai_client(ai::providers::openai::OpenAIClient::new("test").with_base_url(key_url))
        .with_openai_client(
            ai::providers::openai::OpenAIClient::new_chatgpt_oauth(
                &format!("header.{claims}.signature"),
                Some("refresh"),
                "account",
            )
            .with_base_url(login_url)
            .with_oauth_token_url(format!("{login_url}/token")),
        )
}

/// A task sent with the API key leaves an expiring ChatGPT login alone,
/// whichever route is the default, and its requests go with the key.
#[tokio::test]
async fn a_task_on_the_api_key_leaves_an_expiring_login_alone() {
    let (url, bodies) = serve(vec![Answer::Complete]).await;
    let (login, contacted) = counting().await;
    let (mut agent, _events, _commands) = agent(&url, LLMRetryConfig::default());
    routed(&mut agent, ai::OpenAIRoute::ApiKey);
    agent.llm_client = Arc::new(key_beside_an_expiring_login(&url, &login));
    assert_eq!(
        agent.llm_client.openai_default_route(),
        Some(ai::OpenAIRoute::ChatGpt)
    );
    let task = timeout(Duration::from_secs(10), agent.run())
        .await
        .unwrap()
        .unwrap();
    assert!(
        matches!(task.current_state, TaskState::Completed { .. }),
        "{:?}",
        task.current_state
    );
    assert_eq!(bodies.lock().unwrap().len(), 1);
    assert_eq!(contacted.load(std::sync::atomic::Ordering::SeqCst), 0);
}

/// A cache refresh sizes its ping by the route of the task's model: the API
/// key takes OpenAI's smallest output limit, also when the ChatGPT login
/// is the default.
#[tokio::test]
async fn a_cache_refresh_sizes_its_ping_by_the_model_s_route() {
    let (url, bodies) = serve(vec![Answer::Text]).await;
    let (login, contacted) = counting().await;
    let (mut agent, _events, _commands) = agent(&url, LLMRetryConfig::default());
    routed(&mut agent, ai::OpenAIRoute::ApiKey);
    agent.llm_client = Arc::new(key_beside_an_expiring_login(&url, &login));
    agent.task.conversation.system_message = Some("You are a test agent.".into());
    agent.task.conversation.add_user_message("Finish.");
    agent.task.conversation.add_assistant_message("Done.");
    let refresh = agent.refresh_prompt_cache().await.unwrap();
    assert_eq!(refresh.output_cap, Some(16));
    assert_eq!(bodies.lock().unwrap()[0]["max_output_tokens"], 16);
    assert_eq!(contacted.load(std::sync::atomic::Ordering::SeqCst), 0);
}

/// A saved task keeps the route of its model, in its configuration and in
/// its conversation, when it is loaded again.
#[test]
fn a_restored_task_keeps_its_model_s_route() {
    let (mut agent, _events, _commands) = agent("http://127.0.0.1:9", LLMRetryConfig::default());
    for route in [ai::OpenAIRoute::ApiKey, ai::OpenAIRoute::ChatGpt] {
        routed(&mut agent, route);
        let saved = serde_json::to_string(&agent.task).unwrap();
        let restored: Task = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored.conversation.model.openai_route, Some(route));
        assert_eq!(
            restored.agent_config.llm_config.model.openai_route,
            Some(route)
        );
    }
}

/// A request goes one way. A default route changed while a cache refresh
/// waits on its refused ping leaves the capped resend on the API key, and
/// the ChatGPT login, which would take no limit, sees nothing.
#[tokio::test]
async fn a_cache_refresh_keeps_its_route_when_the_default_changes() {
    let installed: Arc<std::sync::OnceLock<ai::LLMClient>> = Arc::default();
    let flipped = installed.clone();
    // The login becomes the default as the first request arrives.
    let (url, bodies) = serve_calling(vec![Answer::RefuseCap, Answer::Text], move |number| {
        if number == 0 {
            flipped
                .get()
                .unwrap()
                .set_openai_default_route(ai::OpenAIRoute::ChatGpt);
        }
    })
    .await;
    let (login, contacted) = counting().await;
    let client = ai::LLMClient::new()
        .with_openai_client(
            ai::providers::openai::OpenAIClient::new_chatgpt_oauth("token", None, "account")
                .with_base_url(&login),
        )
        .with_openai_client(ai::providers::openai::OpenAIClient::new("test").with_base_url(&url));
    assert_eq!(client.openai_default_route(), Some(ai::OpenAIRoute::ApiKey));
    let _ = installed.set(client.clone());
    let (mut agent, _events, _commands) = agent(&url, LLMRetryConfig::default());
    agent.llm_client = Arc::new(client.clone());
    agent.task.conversation.system_message = Some("You are a test agent.".into());
    agent.task.conversation.add_user_message("Probe it.");
    let mut call = ai::Message::new_assistant("");
    call.tool_calls
        .push(super::image_tests::call("call_1", "probe"));
    agent.task.conversation.messages.push(call);
    let refresh = timeout(Duration::from_secs(10), agent.refresh_prompt_cache())
        .await
        .expect("the refresh didn't wait on the login")
        .unwrap();
    assert_eq!(
        client.openai_default_route(),
        Some(ai::OpenAIRoute::ChatGpt)
    );
    assert!(refresh.resent_last_request);
    assert_eq!(refresh.output_cap, Some(1_024));
    let bodies = bodies.lock().unwrap().clone();
    assert_eq!(bodies.len(), 2);
    assert_eq!(bodies[1]["max_output_tokens"], 1_024);
    assert_eq!(contacted.load(std::sync::atomic::Ordering::SeqCst), 0);
}

/// A request goes one way from its first step to its last retry, and the
/// next request reads the default route again. The client's default route
/// changes as each request arrives. The first turn goes by the route the
/// run starts on, and the second turn, failing twice before its answer,
/// goes every time by the route that was the default when it began.
#[tokio::test]
async fn each_request_keeps_its_route_while_the_default_changes() {
    for start in [ai::OpenAIRoute::ApiKey, ai::OpenAIRoute::ChatGpt] {
        let installed: Arc<std::sync::OnceLock<ai::LLMClient>> = Arc::default();
        let toggle = |installed: Arc<std::sync::OnceLock<ai::LLMClient>>| {
            move |_| {
                let client = installed.get().unwrap();
                client.set_openai_default_route(match client.openai_default_route() {
                    Some(ai::OpenAIRoute::ApiKey) => ai::OpenAIRoute::ChatGpt,
                    _ => ai::OpenAIRoute::ApiKey,
                });
            }
        };
        let (first_url, first) = serve_calling(vec![Answer::Call], toggle(installed.clone())).await;
        let (second_url, second) = serve_calling(
            vec![Answer::Unavailable, Answer::Unavailable, Answer::Complete],
            toggle(installed.clone()),
        )
        .await;
        let (key_url, login_url) = match start {
            ai::OpenAIRoute::ApiKey => (&first_url, &second_url),
            ai::OpenAIRoute::ChatGpt => (&second_url, &first_url),
        };
        let client = ai::LLMClient::new()
            .with_openai_client(
                ai::providers::openai::OpenAIClient::new("test").with_base_url(key_url),
            )
            .with_openai_client(
                ai::providers::openai::OpenAIClient::new_chatgpt_oauth(
                    &lasting_token(),
                    None,
                    "account",
                )
                .with_base_url(login_url),
            )
            .with_openai_default_route(start);
        let _ = installed.set(client.clone());
        let (mut agent, _events, _commands) = agent(
            &first_url,
            LLMRetryConfig {
                initial_delay_ms: 1,
                jitter: false,
                ..LLMRetryConfig::default()
            },
        );
        agent.llm_client = Arc::new(client);
        let task = timeout(Duration::from_secs(20), agent.run())
            .await
            .expect("no request waited on the other route")
            .unwrap();
        assert!(
            matches!(task.current_state, TaskState::Completed { .. }),
            "{start:?}: {:?}",
            task.current_state
        );
        assert_eq!(first.lock().unwrap().len(), 1, "{start:?}");
        assert_eq!(second.lock().unwrap().len(), 3, "{start:?}");
        // The saved task still names no route.
        assert_eq!(task.conversation.model.openai_route, None);
    }
}

/// A client set while a request is under way serves the requests that
/// start afterwards, in the same run too, and the request in flight
/// finishes on the route it started on.
#[tokio::test]
async fn the_next_request_takes_a_client_set_during_this_one() {
    let (login_url, login) = serve(vec![Answer::Complete]).await;
    let installed: Arc<std::sync::OnceLock<ai::LLMClient>> = Arc::default();
    let setter = installed.clone();
    let set = login_url.clone();
    let (key_url, key) = serve_calling(vec![Answer::Call], move |_| {
        setter.get().unwrap().set_openai_client(
            ai::providers::openai::OpenAIClient::new_chatgpt_oauth(
                &lasting_token(),
                None,
                "account",
            )
            .with_base_url(&set),
        );
    })
    .await;
    let client = ai::LLMClient::new().with_openai_client(
        ai::providers::openai::OpenAIClient::new("test").with_base_url(&key_url),
    );
    let _ = installed.set(client.clone());
    let (mut agent, _events, _commands) = agent(&key_url, LLMRetryConfig::default());
    agent.llm_client = Arc::new(client);
    let task = timeout(Duration::from_secs(10), agent.run())
        .await
        .unwrap()
        .unwrap();
    assert!(
        matches!(task.current_state, TaskState::Completed { .. }),
        "{:?}",
        task.current_state
    );
    assert_eq!(key.lock().unwrap().len(), 1);
    assert_eq!(login.lock().unwrap().len(), 1);
}

/// A ChatGPT access token that expires in 2100.
fn lasting_token() -> String {
    use base64::Engine as _;
    let claims = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(r#"{"exp":4102444800}"#);
    format!("header.{claims}.signature")
}

/// A run whose login is renewed before its request sends that request with
/// the login, though the default moves to the API key while the renewal
/// is under way.
#[tokio::test]
async fn a_default_changed_during_a_renewal_leaves_the_request_on_the_login() {
    use base64::Engine as _;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let installed: Arc<std::sync::OnceLock<ai::LLMClient>> = Arc::default();
    let toggles = installed.clone();
    let paths: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
    let seen = paths.clone();
    tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let (toggles, seen) = (toggles.clone(), seen.clone());
            tokio::spawn(async move {
                let mut request = Vec::new();
                let head = loop {
                    let mut chunk = [0; 16384];
                    let n = socket.read(&mut chunk).await.unwrap();
                    request.extend_from_slice(&chunk[..n]);
                    let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n") else {
                        continue;
                    };
                    let head = String::from_utf8_lossy(&request[..end]).to_ascii_lowercase();
                    let length: usize = head
                        .lines()
                        .find_map(|line| line.strip_prefix("content-length:"))
                        .map_or(0, |value| value.trim().parse().unwrap());
                    if request.len() >= end + 4 + length {
                        break head;
                    }
                };
                let line = head.lines().next().unwrap_or_default().to_string();
                seen.lock().unwrap().push(line.clone());
                if line.starts_with("post /token") {
                    toggles
                        .get()
                        .unwrap()
                        .set_openai_default_route(ai::OpenAIRoute::ApiKey);
                    let body = r#"{"access_token":"switch-access","refresh_token":"switch-refresh-renewed"}"#;
                    let reply = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    socket.write_all(reply.as_bytes()).await.unwrap();
                    return;
                }
                let call = serde_json::json!({
                    "type": "function_call", "id": "fc_1", "call_id": "call_1",
                    "name": "complete_task", "arguments": "{\"summary\":\"done\"}",
                    "status": "completed"
                });
                let response = serde_json::json!({
                    "id": "resp_1", "object": "response", "created_at": 0,
                    "status": "completed", "model": "gpt-5.6-luna", "output": [call],
                    "usage": {"input_tokens": 1, "output_tokens": 1},
                });
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {}\n\ndata: {}\n\n",
                    serde_json::json!({"type": "response.output_item.done", "output_index": 0, "item": call}),
                    serde_json::json!({"type": "response.completed", "response": response})
                );
                socket.write_all(reply.as_bytes()).await.unwrap();
            });
        }
    });
    let (key, contacted) = counting().await;
    let expires = chrono::Utc::now().timestamp() + 60;
    let claims =
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(format!(r#"{{"exp":{expires}}}"#));
    let client = ai::LLMClient::new()
        .with_openai_client(ai::providers::openai::OpenAIClient::new("test").with_base_url(&key))
        .with_openai_client(
            ai::providers::openai::OpenAIClient::new_chatgpt_oauth(
                &format!("header.{claims}.signature"),
                // Its own refresh token, as a rotation marks the old one spent for
                // the whole process.
                Some("switch-refresh"),
                "account",
            )
            .with_base_url(&url)
            .with_oauth_token_url(format!("{url}/token")),
        );
    let _ = installed.set(client.clone());
    let (mut agent, _events, _commands) = agent(&url, LLMRetryConfig::default());
    agent.llm_client = Arc::new(client);
    let task = timeout(Duration::from_secs(10), agent.run())
        .await
        .expect("the request didn't wait on the API key")
        .unwrap();
    assert!(
        matches!(task.current_state, TaskState::Completed { .. }),
        "{:?}",
        task.current_state
    );
    let paths = paths.lock().unwrap().clone();
    assert_eq!(paths.len(), 2, "{paths:?}");
    assert!(paths[0].starts_with("post /token"), "{paths:?}");
    assert!(paths[1].starts_with("post /responses"), "{paths:?}");
    assert_eq!(contacted.load(std::sync::atomic::Ordering::SeqCst), 0);
}

/// A cache refresh without a route for its model sends nothing, also if a
/// route is added later, and says why.
#[tokio::test]
async fn a_cache_refresh_without_a_route_sends_nothing() {
    let (mut agent, _events, _commands) = agent("http://127.0.0.1:9", LLMRetryConfig::default());
    agent.llm_client = Arc::new(ai::LLMClient::new());
    agent.task.conversation.system_message = Some("You are a test agent.".into());
    agent.task.conversation.add_user_message("Finish.");
    agent.task.conversation.add_assistant_message("Done.");
    match agent.refresh_prompt_cache().await {
        Err(ArkoAgentsError::LLM(ai::Error::MissingApiKey(provider))) => {
            assert_eq!(provider, "OpenAI")
        }
        other => panic!("{other:?}"),
    }
}
