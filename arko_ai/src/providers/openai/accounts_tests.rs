//! Failover between ChatGPT accounts against a mock ChatGPT backend that
//! answers each account (by `chatgpt-account-id`) from its own script.

use super::*;
use crate::{client::LLMClient, model::Model, tool::ToolResult};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::json;
use std::{collections::VecDeque, time::UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// One scripted answer, to the account `account`, at `path`.
struct Answer {
    account: &'static str,
    path: &'static str,
    status: u16,
    body: String,
    headers: Vec<(&'static str, String)>,
    /// How long the mock waits before answering.
    delay: Duration,
    /// How long the mock waits between the head and the body. The request
    /// is accepted at once, and its response ends this much later.
    body_delay: Duration,
}

fn answer(account: &'static str, path: &'static str, status: u16, body: &str) -> Answer {
    Answer {
        account,
        path,
        status,
        body: body.into(),
        headers: Vec::new(),
        delay: Duration::ZERO,
        body_delay: Duration::ZERO,
    }
}

impl Answer {
    fn header(mut self, name: &'static str, value: &str) -> Self {
        self.headers.push((name, value.into()));
        self
    }

    fn after(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }

    fn ending_after(mut self, delay: Duration) -> Self {
        self.body_delay = delay;
        self
    }

    /// The weekly window at `used` percent and, with a balance, credits
    /// left.
    fn weekly(self, used: &str, balance: Option<&str>) -> Self {
        let answer = self
            .header("x-codex-primary-used-percent", used)
            .header("x-codex-primary-window-minutes", "10080");
        match balance {
            Some(balance) => answer
                .header("x-codex-credits-has-credits", "True")
                .header("x-codex-credits-unlimited", "False")
                .header("x-codex-credits-balance", balance),
            None => answer,
        }
    }
}

/// A request the mock received.
#[derive(Debug, Clone)]
struct Seen {
    method: String,
    path: String,
    account: String,
    head: String,
    body: Value,
}

impl Seen {
    fn header(&self, name: &str) -> Option<String> {
        self.head.lines().skip(1).find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.trim()
                .eq_ignore_ascii_case(name)
                .then(|| value.trim().to_string())
        })
    }
}

struct Mock {
    url: String,
    seen: Arc<Mutex<Vec<Seen>>>,
    script: Arc<Mutex<VecDeque<Answer>>>,
}

impl Mock {
    async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let script: Arc<Mutex<VecDeque<Answer>>> = Arc::new(Mutex::new(VecDeque::new()));
        let (recorded, answers) = (seen.clone(), script.clone());
        tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                let (recorded, answers) = (recorded.clone(), answers.clone());
                tokio::spawn(async move {
                    let request = read(&mut socket).await;
                    let scripted = {
                        let mut answers = answers.lock().unwrap();
                        let position = answers.iter().position(|scripted| {
                            scripted.account == request.account
                                && request.path.ends_with(scripted.path)
                        });
                        position.and_then(|position| answers.remove(position))
                    };
                    recorded.lock().unwrap().push(request);
                    let reply = scripted.unwrap_or_else(|| {
                        answer("", "", 500, r#"{"error":{"message":"unscripted request"}}"#)
                    });
                    tokio::time::sleep(reply.delay).await;
                    write(&mut socket, &reply).await;
                });
            }
        });
        Self { url, seen, script }
    }

    fn expect(&self, answers: impl IntoIterator<Item = Answer>) {
        self.script.lock().unwrap().extend(answers);
    }

    /// The requests received since the last call.
    fn take(&self) -> Vec<Seen> {
        std::mem::take(&mut *self.seen.lock().unwrap())
    }

    fn unanswered(&self) -> usize {
        self.script.lock().unwrap().len()
    }
}

async fn read(socket: &mut tokio::net::TcpStream) -> Seen {
    let mut bytes = Vec::new();
    loop {
        let mut chunk = [0; 8192];
        let n = socket.read(&mut chunk).await.unwrap();
        assert!(n > 0, "connection closed mid-request");
        bytes.extend_from_slice(&chunk[..n]);
        let Some(end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") else {
            continue;
        };
        let head = String::from_utf8(bytes[..end].to_vec()).unwrap();
        let length: usize = head
            .lines()
            .find_map(|line| {
                line.to_ascii_lowercase()
                    .strip_prefix("content-length:")
                    .map(|length| length.trim().parse().unwrap())
            })
            .unwrap_or(0);
        if bytes.len() < end + 4 + length {
            continue;
        }
        let body = if length == 0 {
            Value::Null
        } else {
            serde_json::from_slice(&bytes[end + 4..end + 4 + length]).unwrap()
        };
        let mut request_line = head.lines().next().unwrap().split(' ');
        let method = request_line.next().unwrap().to_string();
        let path = request_line.next().unwrap().to_string();
        let mut seen = Seen {
            method,
            path,
            account: String::new(),
            head,
            body,
        };
        seen.account = seen.header("chatgpt-account-id").unwrap_or_default();
        return seen;
    }
}

async fn write(socket: &mut tokio::net::TcpStream, answer: &Answer) {
    let content_type = if answer.body.starts_with("data:") {
        "text/event-stream"
    } else {
        "application/json"
    };
    let extra: String = answer
        .headers
        .iter()
        .map(|(name, value)| format!("{name}: {value}\r\n"))
        .collect();
    let head = format!(
        "HTTP/1.1 {} Test\r\nContent-Type: {content_type}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n",
        answer.status,
        answer.body.len(),
    );
    socket.write_all(head.as_bytes()).await.unwrap();
    if !answer.body_delay.is_zero() {
        socket.flush().await.unwrap();
        tokio::time::sleep(answer.body_delay).await;
    }
    socket.write_all(answer.body.as_bytes()).await.unwrap();
}

/// Expires in 2100.
fn fresh_jwt() -> String {
    let claims = URL_SAFE_NO_PAD.encode(r#"{"exp":4102444800}"#);
    format!("header.{claims}.signature")
}

const PRIMARY: &str = "acct-primary";
const SECONDARY: &str = "acct-secondary";

fn account(label: &str, account_id: &str, url: &str) -> ChatGptAccount {
    let mut client =
        OpenAIClient::new_chatgpt_oauth(&fresh_jwt(), Some("synthetic-refresh"), account_id)
            .with_base_url(url)
            .with_oauth_token_url(format!("{url}/token"));
    client.http_client = crate::providers::http_client_builder()
        .no_proxy()
        .build()
        .unwrap();
    ChatGptAccount::new(label, client)
}

type Events = Arc<Mutex<Vec<ChatGptAccountEvent>>>;

/// `primary` and `secondary` on `mock`, checked on every request (no
/// interval), with their events collected.
fn pool(mock: &Mock) -> (ChatGptAccounts, Events) {
    let events: Events = Arc::default();
    let recorded = events.clone();
    let accounts = ChatGptAccounts::new([
        account("primary", PRIMARY, &mock.url),
        account("secondary", SECONDARY, &mock.url),
    ])
    .unwrap()
    .with_status_check_interval(Duration::ZERO)
    .with_usage_url(format!("{}/wham/usage", mock.url))
    .with_observer(move |event| recorded.lock().unwrap().push(event.clone()));
    (accounts, events)
}

fn take(events: &Events) -> Vec<ChatGptAccountEvent> {
    std::mem::take(&mut *events.lock().unwrap())
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn at(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(seconds)
}

fn sse(events: &[Value]) -> String {
    events
        .iter()
        .map(|event| format!("data: {event}\n\n"))
        .collect()
}

/// A turn answering `text` after reasoning whose encrypted content is
/// `encrypted`.
fn turn(encrypted: &str, text: &str) -> String {
    sse(&[
        json!({"type": "response.created", "response": {"model": "gpt-6-astra"}}),
        json!({"type": "response.output_item.done", "output_index": 0, "item":
            {"type": "reasoning", "id": format!("rs_{encrypted}"), "summary": [], "encrypted_content": encrypted}}),
        json!({"type": "response.output_text.delta", "output_index": 1, "delta": text}),
        json!({"type": "response.output_item.done", "output_index": 1, "item":
            {"type": "message", "id": "msg_1", "status": "completed", "role": "assistant",
             "content": [{"type": "output_text", "text": text, "annotations": []}]}}),
        json!({"type": "response.completed", "response": {
            "id": "resp_1", "object": "response", "created_at": 0, "status": "completed",
            "model": "gpt-6-astra", "output": [], "usage": {"input_tokens": 1, "output_tokens": 1}}}),
    ])
}

fn usage_limit(resets_at: u64) -> String {
    json!({"error": {"type": "usage_limit_reached", "message": "The usage limit has been reached",
        "plan_type": "pro", "resets_at": resets_at}})
    .to_string()
}

fn usage_status(allowed: bool, has_credits: bool) -> String {
    json!({
        "plan_type": "pro",
        "rate_limit": {"allowed": allowed, "limit_reached": !allowed,
            "primary_window": {"used_percent": if allowed { 20 } else { 100 },
                "limit_window_seconds": 18000, "reset_after_seconds": 3600, "reset_at": unix_now() + 3600},
            "secondary_window": null},
        "credits": {"has_credits": has_credits, "unlimited": false, "balance": "0"},
        "spend_control": {"reached": false},
        "rate_limit_reached_type": null,
        "rate_limit_reset_credits": {"available_count": 2},
    })
    .to_string()
}

fn conversation() -> Conversation {
    let mut conversation = Conversation::new(Model::openai_gpt_6_astra());
    conversation.add_user_message("Audit src/lib.rs.");
    conversation
}

fn responses(seen: &[Seen]) -> Vec<&Seen> {
    seen.iter().filter(|seen| seen.method == "POST").collect()
}

fn text(response: &GenerationResponse) -> String {
    response
        .message
        .content
        .iter()
        .filter_map(crate::message::Content::as_text)
        .collect()
}

async fn within<T>(future: impl std::future::Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(10), future)
        .await
        .expect("the test finished in time")
}

#[tokio::test]
async fn a_usage_limit_moves_the_request_to_the_next_account_at_once() {
    within(async {
        let mock = Mock::start().await;
        let (accounts, events) = pool(&mock);
        let client = LLMClient::new().with_chatgpt_accounts(accounts.clone());
        let resets_at = unix_now() + 3600;
        mock.expect([
            answer(PRIMARY, "/responses", 429, &usage_limit(resets_at)),
            answer(
                SECONDARY,
                "/responses",
                200,
                &turn("enc_b", "from secondary"),
            ),
            answer(SECONDARY, "/responses", 200, &turn("enc_b2", "again")),
        ]);

        let config = GenerationConfig::default();
        let first = client
            .generate_text(&conversation(), config.clone())
            .await
            .unwrap();
        assert_eq!(text(&first), "from secondary");
        assert_eq!(first.model_call_usage.account.as_deref(), Some("secondary"));
        let seen = mock.take();
        let accounts_tried: Vec<&str> = seen.iter().map(|seen| seen.account.as_str()).collect();
        assert_eq!(accounts_tried, [PRIMARY, SECONDARY]);
        // The same request, unchanged, went to the secondary.
        assert_eq!(seen[0].body, seen[1].body);

        let events = take(&events);
        assert_eq!(
            events,
            [
                ChatGptAccountEvent::Exhausted {
                    account: "primary".into(),
                    resets_at: events.first().and_then(|event| match event {
                        ChatGptAccountEvent::Exhausted { resets_at, .. } => *resets_at,
                        _ => None,
                    }),
                    code: Some("usage_limit_reached".into()),
                },
                ChatGptAccountEvent::Switched {
                    from: "primary".into(),
                    to: "secondary".into(),
                    reason: SwitchReason::Exhausted,
                },
            ]
        );
        let ChatGptAccountEvent::Exhausted {
            resets_at: Some(reported),
            ..
        } = &events[0]
        else {
            panic!("no reset time")
        };
        let reported = reported.duration_since(UNIX_EPOCH).unwrap().as_secs();
        assert!(
            reported.abs_diff(resets_at) <= 2,
            "{reported} vs {resets_at}"
        );
        assert!(events[1].to_string().contains("`secondary`"));

        let statuses = accounts.statuses();
        assert!(statuses[0].exhausted && !statuses[0].active);
        assert_eq!(
            statuses[0].error_code.as_deref(),
            Some("usage_limit_reached")
        );
        assert!(!statuses[1].exhausted && statuses[1].active);
        assert_eq!(accounts.active_account().as_deref(), Some("secondary"));

        // Streaming, the next request goes straight to the secondary after
        // a check finds the primary still used up.
        mock.expect([answer(
            PRIMARY,
            "/wham/usage",
            200,
            &usage_status(false, false),
        )]);
        let mut stream = client
            .generate_stream(&conversation(), config.clone())
            .await
            .unwrap();
        let mut end = None;
        while let Some(event) = stream.next().await {
            if let StreamEvent::End(response) = event.unwrap() {
                end = Some(response);
            }
        }
        assert_eq!(
            end.unwrap().model_call_usage.account.as_deref(),
            Some("secondary")
        );
        let seen = mock.take();
        assert_eq!(seen.len(), 2);
        assert_eq!(
            (seen[0].method.as_str(), seen[0].account.as_str()),
            ("GET", PRIMARY)
        );
        assert_eq!(responses(&seen)[0].account, SECONDARY);
        assert_eq!(mock.unanswered(), 0);
    })
    .await;
}

#[tokio::test]
async fn every_account_exhausted_fails_with_the_earliest_reset() {
    within(async {
        let mock = Mock::start().await;
        let (accounts, events) = pool(&mock);
        let accounts = accounts.with_status_check_interval(Duration::from_secs(3600));
        let now = unix_now();
        mock.expect([
            answer(PRIMARY, "/responses", 429, &usage_limit(now + 7200)),
            answer(SECONDARY, "/responses", 429, &usage_limit(now + 3600)),
        ]);
        let error = accounts
            .generate_text(&conversation(), &GenerationConfig::default())
            .await
            .unwrap_err();
        assert!(error.is_usage_limit(), "{error}");
        let wait = error.retry_after().unwrap().as_secs();
        assert!((3590..=3600).contains(&wait), "{wait}");
        assert_eq!(responses(&mock.take()).len(), 2);
        let reported = take(&events);
        assert!(matches!(
            reported.last(),
            Some(ChatGptAccountEvent::AllExhausted { resets_at: Some(_) })
        ));
        assert_eq!(
            reported
                .iter()
                .filter(|event| matches!(event, ChatGptAccountEvent::Exhausted { .. }))
                .count(),
            2
        );

        // Until a reset or a check, requests fail at once, without being sent
        // and without another notification.
        let again = accounts
            .generate_text(&conversation(), &GenerationConfig::default())
            .await
            .unwrap_err();
        assert!(again.is_usage_limit());
        assert!(again.retry_after().unwrap().as_secs() <= 3600);
        assert!(mock.take().is_empty());
        assert!(take(&events).is_empty());
    })
    .await;
}

#[tokio::test]
async fn requests_move_back_once_the_usage_endpoint_allows_the_primary() {
    within(async {
        let mock = Mock::start().await;
        let (accounts, events) = pool(&mock);
        mock.expect([
            answer(PRIMARY, "/responses", 429, &usage_limit(unix_now() + 3600)),
            answer(SECONDARY, "/responses", 200, &turn("enc_b", "secondary")),
        ]);
        accounts
            .generate_text(&conversation(), &GenerationConfig::default())
            .await
            .unwrap();
        mock.take();
        take(&events);

        // Still used up, so the secondary goes on serving.
        mock.expect([
            answer(PRIMARY, "/wham/usage", 200, &usage_status(false, false)),
            answer(SECONDARY, "/responses", 200, &turn("enc_b2", "secondary")),
        ]);
        let response = accounts
            .generate_text(&conversation(), &GenerationConfig::default())
            .await
            .unwrap();
        assert_eq!(
            response.model_call_usage.account.as_deref(),
            Some("secondary")
        );
        let seen = mock.take();
        let check = &seen[0];
        assert_eq!(
            (check.method.as_str(), check.account.as_str()),
            ("GET", PRIMARY)
        );
        assert!(
            check
                .header("authorization")
                .unwrap()
                .starts_with("Bearer ")
        );
        assert!(take(&events).is_empty());
        let status = accounts.statuses()[0].usage.clone().unwrap();
        assert_eq!(status.allowed, Some(false));
        assert_eq!(status.reset_credits_available, Some(2));

        // Reading an account's usage changes nothing else.
        mock.expect([answer(
            SECONDARY,
            "/wham/usage",
            200,
            &usage_status(true, true),
        )]);
        let read = accounts.read_usage("secondary").await.unwrap();
        assert_eq!(read.usable(), Some(true));
        assert!(accounts.read_usage("nobody").await.is_err());
        let statuses = accounts.statuses();
        assert_eq!(statuses[1].usage, Some(read));
        assert!(statuses[0].exhausted && !statuses[1].exhausted);
        assert_eq!(mock.take()[0].account, SECONDARY);
        assert!(take(&events).is_empty());

        // The operator pressed a usage reset, so the next check allows it.
        mock.expect([
            answer(PRIMARY, "/wham/usage", 200, &usage_status(true, false)),
            answer(PRIMARY, "/responses", 200, &turn("enc_a", "primary")),
        ]);
        let response = accounts
            .generate_text(&conversation(), &GenerationConfig::default())
            .await
            .unwrap();
        assert_eq!(
            response.model_call_usage.account.as_deref(),
            Some("primary")
        );
        assert_eq!(
            take(&events),
            [
                ChatGptAccountEvent::Usable {
                    account: "primary".into(),
                    reason: UsableReason::StatusCheck,
                },
                ChatGptAccountEvent::Switched {
                    from: "secondary".into(),
                    to: "primary".into(),
                    reason: SwitchReason::Restored,
                },
            ]
        );
        assert_eq!(mock.unanswered(), 0);
    })
    .await;
}

#[tokio::test]
async fn credits_keep_an_account_usable() {
    within(async {
        let mock = Mock::start().await;
        let (accounts, events) = pool(&mock);
        mock.expect([
            answer(PRIMARY, "/responses", 429, &usage_limit(unix_now() + 3600)),
            answer(SECONDARY, "/responses", 200, &turn("enc_b", "secondary")),
        ]);
        accounts
            .generate_text(&conversation(), &GenerationConfig::default())
            .await
            .unwrap();
        take(&events);

        // Out of plan usage, but with credits (usable, as Codex decides).
        mock.expect([
            answer(PRIMARY, "/wham/usage", 200, &usage_status(false, true)),
            answer(PRIMARY, "/responses", 200, &turn("enc_a", "primary"))
                .header("x-codex-primary-used-percent", "100")
                .header("x-codex-primary-window-minutes", "300")
                .header("x-codex-credits-has-credits", "true")
                .header("x-codex-credits-unlimited", "false")
                .header("x-codex-credits-balance", "33950"),
        ]);
        let response = accounts
            .generate_text(&conversation(), &GenerationConfig::default())
            .await
            .unwrap();
        assert_eq!(
            response.model_call_usage.account.as_deref(),
            Some("primary")
        );
        // The check is the first report of the window used up with credits
        // left, and the response's headers, saying the same, add nothing.
        let events = take(&events);
        assert_eq!(
            using_credits_events(&events),
            [&ChatGptAccountEvent::UsingCredits {
                account: "primary".into(),
                balance: Some("0".into()),
            }]
        );
        let status = &accounts.statuses()[0];
        assert!(status.using_credits());
        let credits = status.plan_usage.as_ref().unwrap().credits.as_ref();
        assert_eq!(credits.unwrap().balance.as_deref(), Some("33950"));
    })
    .await;
}

#[tokio::test]
async fn the_reset_time_and_mark_usable_bring_an_account_back_without_a_check() {
    within(async {
        let mock = Mock::start().await;
        let (accounts, events) = pool(&mock);
        let mut accounts = accounts.with_status_check_interval(Duration::from_secs(3600));
        let clock = Arc::new(Mutex::new(SystemTime::now()));
        accounts.clock = Some(clock.clone());
        mock.expect([
            answer(PRIMARY, "/responses", 429, &usage_limit(unix_now() + 600)),
            answer(SECONDARY, "/responses", 200, &turn("enc_b", "secondary")),
        ]);
        accounts
            .generate_text(&conversation(), &GenerationConfig::default())
            .await
            .unwrap();
        take(&events);

        // Eleven minutes later the reset time has passed.
        *clock.lock().unwrap() += Duration::from_secs(660);
        mock.expect([answer(
            PRIMARY,
            "/responses",
            200,
            &turn("enc_a", "primary"),
        )]);
        let response = accounts
            .generate_text(&conversation(), &GenerationConfig::default())
            .await
            .unwrap();
        assert_eq!(
            response.model_call_usage.account.as_deref(),
            Some("primary")
        );
        assert_eq!(
            take(&events)[0],
            ChatGptAccountEvent::Usable {
                account: "primary".into(),
                reason: UsableReason::ResetTimePassed,
            }
        );
        assert!(mock.take().iter().all(|seen| seen.method == "POST"));

        // Exhausted again, and the operator says it was reset.
        mock.expect([
            answer(PRIMARY, "/responses", 429, &usage_limit(unix_now() + 3600)),
            answer(SECONDARY, "/responses", 200, &turn("enc_b2", "secondary")),
        ]);
        accounts
            .generate_text(&conversation(), &GenerationConfig::default())
            .await
            .unwrap();
        take(&events);
        accounts.mark_usable("primary").unwrap();
        assert!(accounts.mark_usable("nobody").is_err());
        assert_eq!(
            take(&events),
            [ChatGptAccountEvent::Usable {
                account: "primary".into(),
                reason: UsableReason::MarkedUsable,
            }]
        );
        mock.expect([answer(
            PRIMARY,
            "/responses",
            200,
            &turn("enc_a2", "primary"),
        )]);
        let response = accounts
            .generate_text(&conversation(), &GenerationConfig::default())
            .await
            .unwrap();
        assert_eq!(
            response.model_call_usage.account.as_deref(),
            Some("primary")
        );
        assert_eq!(mock.unanswered(), 0);
    })
    .await;
}

#[tokio::test]
async fn check_now_reads_every_exhausted_account_and_a_failed_check_allows_a_trial() {
    within(async {
        let mock = Mock::start().await;
        let (accounts, events) = pool(&mock);
        let accounts = accounts.with_status_check_interval(Duration::from_secs(3600));
        mock.expect([
            answer(PRIMARY, "/responses", 429, &usage_limit(unix_now() + 3600)),
            answer(SECONDARY, "/responses", 200, &turn("enc_b", "secondary")),
        ]);
        accounts
            .generate_text(&conversation(), &GenerationConfig::default())
            .await
            .unwrap();
        take(&events);
        mock.take();

        // The usage endpoint refuses the check, so nothing is decided, and the
        // next request tries the account.
        mock.expect([answer(
            PRIMARY,
            "/wham/usage",
            403,
            r#"{"detail":"forbidden"}"#,
        )]);
        let statuses = accounts.check_now().await;
        assert!(statuses[0].exhausted && statuses[0].usage.is_none());
        assert!(take(&events).is_empty());
        assert_eq!(mock.take()[0].method, "GET");

        // The trial is refused again (set aside quietly, served by the
        // secondary, and not tried again before the next check).
        mock.expect([
            answer(PRIMARY, "/responses", 429, &usage_limit(unix_now() + 3600)),
            answer(SECONDARY, "/responses", 200, &turn("enc_b2", "secondary")),
            answer(SECONDARY, "/responses", 200, &turn("enc_b3", "secondary")),
        ]);
        for _ in 0..2 {
            let response = accounts
                .generate_text(&conversation(), &GenerationConfig::default())
                .await
                .unwrap();
            assert_eq!(
                response.model_call_usage.account.as_deref(),
                Some("secondary")
            );
        }
        let tried: Vec<String> = mock.take().into_iter().map(|seen| seen.account).collect();
        assert_eq!(tried, [PRIMARY, SECONDARY, SECONDARY]);
        assert!(take(&events).is_empty());

        // A trial failing for another reason falls through as well.
        mock.expect([
            answer(PRIMARY, "/wham/usage", 503, "{}"),
            answer(
                PRIMARY,
                "/responses",
                500,
                r#"{"error":{"message":"oops"}}"#,
            ),
            answer(SECONDARY, "/responses", 200, &turn("enc_b4", "secondary")),
        ]);
        accounts.check_now().await;
        let response = accounts
            .generate_text(&conversation(), &GenerationConfig::default())
            .await
            .unwrap();
        assert_eq!(
            response.model_call_usage.account.as_deref(),
            Some("secondary")
        );
        assert!(accounts.statuses()[0].exhausted);
        assert!(take(&events).is_empty());
        assert_eq!(mock.unanswered(), 0);

        // A check that allows it while the backend still refuses it (a
        // limit the check doesn't show), tried once, nobody notified.
        mock.expect([
            answer(PRIMARY, "/wham/usage", 200, &usage_status(true, false)),
            answer(PRIMARY, "/responses", 429, &usage_limit(unix_now() + 3600)),
            answer(SECONDARY, "/responses", 200, &turn("enc_b5", "secondary")),
        ]);
        let statuses = accounts.check_now().await;
        assert!(statuses[0].exhausted);
        assert_eq!(statuses[0].retry, Some(UsableReason::StatusCheck));
        assert_eq!(statuses[0].usage.as_ref().unwrap().allowed, Some(true));
        assert!(statuses[0].checked_at.is_some());
        let response = accounts
            .generate_text(&conversation(), &GenerationConfig::default())
            .await
            .unwrap();
        assert_eq!(
            response.model_call_usage.account.as_deref(),
            Some("secondary")
        );
        assert!(take(&events).is_empty());
        assert_eq!(accounts.statuses()[0].retry, None);

        // Allowed, and accepted, so taken back.
        mock.expect([
            answer(PRIMARY, "/wham/usage", 200, &usage_status(true, false)),
            answer(PRIMARY, "/responses", 200, &turn("enc_a", "primary")),
        ]);
        accounts.check_now().await;
        let response = accounts
            .generate_text(&conversation(), &GenerationConfig::default())
            .await
            .unwrap();
        assert_eq!(
            response.model_call_usage.account.as_deref(),
            Some("primary")
        );
        assert_eq!(
            take(&events),
            [
                ChatGptAccountEvent::Usable {
                    account: "primary".into(),
                    reason: UsableReason::StatusCheck,
                },
                ChatGptAccountEvent::Switched {
                    from: "secondary".into(),
                    to: "primary".into(),
                    reason: SwitchReason::Restored,
                },
            ]
        );
        assert!(!accounts.statuses()[0].exhausted);
        assert_eq!(mock.unanswered(), 0);
    })
    .await;
}

#[tokio::test]
async fn a_refusal_streamed_before_any_output_moves_the_request() {
    within(async {
        let mock = Mock::start().await;
        let (accounts, events) = pool(&mock);
        let failed = sse(&[
            json!({"type": "response.created", "response": {"model": "gpt-6-astra"}}),
            json!({"type": "response.failed", "response": {"status": "failed",
                "error": {"code": "usage_limit_reached", "message": "The usage limit has been reached"}}}),
        ]);
        mock.expect([
            answer(PRIMARY, "/responses", 200, &failed),
            answer(SECONDARY, "/responses", 200, &turn("enc_b", "secondary")),
        ]);
        let mut stream = accounts
            .generate_stream(&conversation(), &GenerationConfig::default())
            .await
            .unwrap();
        let mut end = None;
        while let Some(event) = stream.next().await {
            if let StreamEvent::End(response) = event.unwrap() {
                end = Some(response);
            }
        }
        assert_eq!(
            end.unwrap().model_call_usage.account.as_deref(),
            Some("secondary")
        );
        assert!(matches!(
            take(&events)[..],
            [
                ChatGptAccountEvent::Exhausted { .. },
                ChatGptAccountEvent::Switched { .. }
            ]
        ));
    })
    .await;
}

#[tokio::test]
async fn a_refusal_after_output_fails_the_stream_with_a_transient_error() {
    within(async {
        let mock = Mock::start().await;
        let (accounts, _events) = pool(&mock);
        let failed = sse(&[
            json!({"type": "response.output_text.delta", "output_index": 0, "delta": "partial"}),
            json!({"type": "response.failed", "response": {"status": "failed",
                "error": {"code": "usage_limit_reached", "message": "The usage limit has been reached"}}}),
        ]);
        mock.expect([answer(PRIMARY, "/responses", 200, &failed)]);
        let mut stream = accounts
            .generate_stream(&conversation(), &GenerationConfig::default())
            .await
            .unwrap();
        assert!(matches!(
            stream.next().await,
            Some(Ok(StreamEvent::TextChunk(_)))
        ));
        let error = stream.next().await.unwrap().unwrap_err();
        assert!(matches!(error, Error::StreamTruncated(_)), "{error}");
        assert!(error.is_retryable() && !error.is_usage_limit());
        assert!(stream.next().await.is_none());
        assert!(accounts.statuses()[0].exhausted);
    })
    .await;
}

/// The request's reasoning items' encrypted contents, and its turn-state
/// header.
fn replayed(seen: &Seen) -> (Vec<String>, Option<String>) {
    let reasoning = seen.body["input"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["type"] == "reasoning")
        .map(|item| item["encrypted_content"].as_str().unwrap().to_string())
        .collect();
    (reasoning, seen.header("x-codex-turn-state"))
}

#[tokio::test]
async fn each_account_is_sent_only_its_own_reasoning_and_turn_state() {
    within(async {
        let mock = Mock::start().await;
        let (accounts, _events) = pool(&mock);
        let accounts = accounts.with_status_check_interval(Duration::from_secs(3600));
        let config = GenerationConfig::default();
        let mut conversation = conversation();
        // Reasoning from before this process counts as the primary's.
        conversation.add_assistant_message_with_reasoning(
            "Earlier.",
            ReasoningArtifact::OpenAIEncryptedReasoning {
                items: vec![crate::reasoning::OpenAIReasoningItem {
                    encrypted_content: "enc_old".into(),
                    summaries: None,
                    id: None,
                }],
            },
        );
        conversation.add_user_message("Go on.");

        // The primary serves a tool turn and issues a turn-state token.
        let tool_turn = sse(&[
            json!({"type": "response.output_item.done", "output_index": 0, "item":
                {"type": "reasoning", "id": "rs_a", "summary": [], "encrypted_content": "enc_a"}}),
            json!({"type": "response.output_item.done", "output_index": 1, "item":
                {"type": "function_call", "id": "fc_1", "call_id": "call_1", "name": "read_file",
                 "arguments": "{}", "status": "completed"}}),
            json!({"type": "response.completed", "response": {
                "id": "resp_a", "object": "response", "created_at": 0, "status": "completed",
                "model": "gpt-6-astra", "output": [], "usage": {"input_tokens": 1, "output_tokens": 1}}}),
        ]);
        mock.expect([answer(PRIMARY, "/responses", 200, &tool_turn)
            .header("x-codex-turn-state", "ts_primary")]);
        let response = accounts.generate_text(&conversation, &config).await.unwrap();
        let results = response
            .message
            .tool_calls
            .iter()
            .map(|call| ToolResult::from_tool_call(call, "contents"))
            .collect();
        conversation.add_assistant_message_from_response(response);
        conversation.add_tool_results(results);
        assert_eq!(conversation.current_openai_turn_state(), Some("ts_primary"));
        mock.take();

        // Within the same turn the primary is exhausted, so the secondary gets
        // neither the primary's reasoning nor its turn-state token, but the
        // rest of the conversation unchanged.
        mock.expect([
            answer(PRIMARY, "/responses", 429, &usage_limit(unix_now() + 3600)),
            answer(SECONDARY, "/responses", 200, &turn("enc_b", "done"))
                .header("x-codex-turn-state", "ts_secondary"),
        ]);
        let response = accounts.generate_text(&conversation, &config).await.unwrap();
        conversation.add_assistant_message_from_response(response);
        let seen = mock.take();
        assert_eq!(
            replayed(&seen[0]),
            (
                vec!["enc_old".to_string(), "enc_a".to_string()],
                Some("ts_primary".to_string())
            )
        );
        assert_eq!(replayed(&seen[1]), (vec![], None));
        let call_items = |seen: &Seen| {
            seen.body["input"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|item| item["type"] != "reasoning")
                .cloned()
                .collect::<Vec<_>>()
        };
        assert_eq!(call_items(&seen[0]), call_items(&seen[1]));
        // The conversation itself keeps everything.
        assert_eq!(conversation.current_openai_turn_state(), Some("ts_primary"));

        // The secondary goes on with its own reasoning only.
        conversation.add_user_message("And then?");
        mock.expect([answer(SECONDARY, "/responses", 200, &turn("enc_b2", "more"))]);
        let response = accounts.generate_text(&conversation, &config).await.unwrap();
        conversation.add_assistant_message_from_response(response);
        assert_eq!(replayed(&mock.take()[0]), (vec!["enc_b".to_string()], None));

        // Back on the primary, with its own reasoning, not the secondary's.
        accounts.mark_usable("primary").unwrap();
        conversation.add_user_message("Finish.");
        mock.expect([answer(PRIMARY, "/responses", 200, &turn("enc_a2", "end"))]);
        accounts.generate_text(&conversation, &config).await.unwrap();
        assert_eq!(
            replayed(&mock.take()[0]),
            (vec!["enc_old".to_string(), "enc_a".to_string()], None)
        );
    })
    .await;
}

#[tokio::test]
async fn the_llm_client_applies_its_openai_settings_to_every_account() {
    within(async {
        let mock = Mock::start().await;
        let (accounts, _events) = pool(&mock);
        let client = LLMClient::new()
            .with_chatgpt_accounts(accounts)
            .with_openai_originator("arko-test")
            .with_openai_user_agent("arko-test/1");
        assert!(client.uses_chatgpt_oauth(&Model::openai_gpt_6_astra()));
        assert!(client.chatgpt_accounts().is_some());
        assert_eq!(
            client
                .openai_chatgpt_oauth_credentials()
                .await
                .unwrap()
                .account_id,
            PRIMARY
        );
        assert!(
            client
                .update_openai_auth(OpenAIAuth::ApiKey("key".into()))
                .await
                .is_err()
        );
        mock.expect([
            answer(PRIMARY, "/responses", 429, &usage_limit(unix_now() + 3600)),
            answer(SECONDARY, "/responses", 200, &turn("enc_b", "ok")),
            answer(PRIMARY, "/wham/usage", 200, &usage_status(false, false)),
        ]);
        client
            .generate_text(&conversation(), GenerationConfig::default())
            .await
            .unwrap();
        // The credentials of the account the next request goes to.
        assert_eq!(
            client
                .openai_chatgpt_oauth_credentials()
                .await
                .unwrap()
                .account_id,
            SECONDARY
        );
        // The next request checks the account set aside first, with this
        // client's settings too.
        mock.expect([
            answer(PRIMARY, "/wham/usage", 200, &usage_status(false, false)),
            answer(SECONDARY, "/responses", 200, &turn("enc_b2", "ok")),
        ]);
        client
            .generate_text(&conversation(), GenerationConfig::default())
            .await
            .unwrap();
        let seen = mock.take();
        assert_eq!(seen.len(), 4, "{seen:?}");
        assert!(seen.iter().any(|seen| seen.path.ends_with("/wham/usage")));
        for seen in seen {
            if seen.method == "POST" {
                assert_eq!(seen.header("originator").as_deref(), Some("arko-test"));
            }
            assert_eq!(seen.header("user-agent").as_deref(), Some("arko-test/1"));
        }
        // A check made on the list itself goes with its clients as given.
        mock.expect([answer(
            PRIMARY,
            "/wham/usage",
            200,
            &usage_status(false, false),
        )]);
        client.chatgpt_accounts().unwrap().check_now().await;
        let seen = mock.take();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].header("user-agent"), None);

        // A single account set afterwards replaces the list.
        let single = client.with_openai_client(account("solo", PRIMARY, &mock.url).client);
        assert!(single.chatgpt_accounts().is_none());
        mock.expect([answer(PRIMARY, "/responses", 200, &turn("enc_s", "solo"))]);
        let response = single
            .generate_text(&conversation(), GenerationConfig::default())
            .await
            .unwrap();
        assert_eq!(response.model_call_usage.account, None);
    })
    .await;
}

#[test]
fn account_lists_are_validated() {
    let url = "http://127.0.0.1:9";
    assert!(ChatGptAccounts::new([]).is_err());
    assert!(ChatGptAccounts::new([account("a", "one", url), account("a", "two", url)]).is_err());
    assert!(ChatGptAccounts::new([account(" ", "one", url)]).is_err());
    assert!(ChatGptAccounts::new([account("a", "one", url), account("b", "one", url)]).is_err());
    let api_key = ChatGptAccount::new("key", OpenAIClient::new("sk-synthetic"));
    assert!(ChatGptAccounts::new([account("a", "one", url), api_key]).is_err());
    let accounts =
        ChatGptAccounts::new([account("a", "one", url), account("b", "two", url)]).unwrap();
    assert_eq!(accounts.accounts().len(), 2);
    assert_eq!(accounts.active_account(), None);
    // No secret in Debug output.
    let debug = format!("{accounts:?}");
    assert!(debug.contains("\"a\"") && !debug.contains("one") && !debug.contains("refresh"));
}

#[test]
fn usage_endpoint_reports_are_read_as_codex_reads_them() {
    let status = ChatGptUsageStatus::from_json(&json!({
        "plan_type": "pro",
        "rate_limit": {"allowed": false, "limit_reached": true,
            "primary_window": {"used_percent": 100, "limit_window_seconds": 18000,
                "reset_after_seconds": 120, "reset_at": 1_900_000_000u64},
            "secondary_window": {"used_percent": 40, "limit_window_seconds": 604800,
                "reset_after_seconds": 9000, "reset_at": 1_900_500_000u64}},
        "credits": {"has_credits": false, "unlimited": false, "balance": "0"},
        "spend_control": {"reached": false},
        "rate_limit_reached_type": {"type": "rate_limit_reached"},
        "rate_limit_reset_credits": {"available_count": 2},
    }));
    assert_eq!(status.plan_type.as_deref(), Some("pro"));
    assert_eq!(status.allowed, Some(false));
    assert_eq!(status.limit_reached, Some(true));
    assert_eq!(
        status.primary,
        Some(PlanUsageWindow {
            used_percent: 100.0,
            window_minutes: Some(300),
            resets_at: Some(1_900_000_000),
            reset_after_seconds: Some(120),
        })
    );
    assert_eq!(
        status.secondary.as_ref().unwrap().window_minutes,
        Some(10_080)
    );
    assert_eq!(
        status.limit_reached_type.as_deref(),
        Some("rate_limit_reached")
    );
    assert_eq!(status.reset_credits_available, Some(2));
    assert_eq!(status.usable(), Some(false));
    assert_eq!(status.exhausted_until(), Some(at(1_900_000_000)));

    let allowed = |allowed: bool, has_credits: bool, reached: Option<&str>| ChatGptUsageStatus {
        allowed: Some(allowed),
        credits: Some(PlanCredits {
            has_credits,
            ..PlanCredits::default()
        }),
        limit_reached_type: reached.map(String::from),
        ..ChatGptUsageStatus::default()
    };
    assert_eq!(allowed(true, false, None).usable(), Some(true));
    // Credits make an exhausted plan usable, as in Codex.
    assert_eq!(allowed(false, true, None).usable(), Some(true));
    // Unless a limit type (such as depleted credits) is reported.
    assert_eq!(
        allowed(false, true, Some("workspace_owner_credits_depleted")).usable(),
        Some(false)
    );
    let mut spent = allowed(true, false, None);
    spent.spend_control_reached = Some(true);
    assert_eq!(spent.usable(), Some(false));
    // Without `rate_limit.allowed` a check can't tell.
    assert_eq!(ChatGptUsageStatus::from_json(&json!({})).usable(), None);
    assert_eq!(
        ChatGptUsageStatus::from_json(&json!({"rate_limit_reached_type": null})).limit_reached_type,
        None
    );
}

#[test]
fn credit_and_quota_walls_exhaust_an_account_but_other_errors_do_not() {
    let error = |status: u16, body: &str| Error::provider_error("test", Some(status), None, body);
    for body in [
        r#"{"error":{"type":"usage_limit_reached","resets_at":1900000000}}"#,
        r#"{"error":{"type":"usage_not_included"}}"#,
        r#"{"error":{"code":"credit_balance_exhausted"}}"#,
        r#"{"error":{"code":"insufficient_quota"}}"#,
    ] {
        assert!(exhausts_account(&error(429, body)), "{body}");
    }
    for (status, body) in [
        (429, r#"{"error":{"code":"rate_limit_exceeded"}}"#),
        (401, r#"{"error":{"code":"token_expired"}}"#),
        (500, r#"{"error":{"message":"oops"}}"#),
        (400, r#"{"error":{"code":"context_length_exceeded"}}"#),
    ] {
        assert!(!exhausts_account(&error(status, body)), "{body}");
    }
}

fn exhausted_count(events: &[ChatGptAccountEvent]) -> usize {
    events
        .iter()
        .filter(|event| matches!(event, ChatGptAccountEvent::Exhausted { .. }))
        .count()
}

/// Three requests sent to the first account at once, all refused, then
/// served by the second.
async fn three_refused_at_once(mock: &Mock, accounts: &ChatGptAccounts) {
    let resets = unix_now() + 3600;
    let slow = Duration::from_millis(300);
    mock.expect([
        answer(PRIMARY, "/responses", 429, &usage_limit(resets)).after(slow),
        answer(PRIMARY, "/responses", 429, &usage_limit(resets)).after(slow),
        answer(PRIMARY, "/responses", 429, &usage_limit(resets)).after(slow),
        answer(SECONDARY, "/responses", 200, &turn("enc_1", "s")),
        answer(SECONDARY, "/responses", 200, &turn("enc_2", "s")),
        answer(SECONDARY, "/responses", 200, &turn("enc_3", "s")),
    ]);
    let config = GenerationConfig::default();
    let conversation = conversation();
    let (a, b, c) = tokio::join!(
        accounts.generate_text(&conversation, &config),
        accounts.generate_text(&conversation, &config),
        accounts.generate_text(&conversation, &config),
    );
    for result in [a, b, c] {
        assert_eq!(
            result.unwrap().model_call_usage.account.as_deref(),
            Some("secondary")
        );
    }
    let tried: Vec<String> = responses(&mock.take())
        .iter()
        .map(|seen| seen.account.clone())
        .collect();
    assert_eq!(
        tried.iter().filter(|account| *account == PRIMARY).count(),
        3
    );
    assert_eq!(mock.unanswered(), 0);
}

#[tokio::test]
async fn requests_refused_at_once_report_the_account_exhausted_once() {
    within(async {
        let mock = Mock::start().await;
        let (accounts, events) = pool(&mock);
        let accounts = accounts.with_status_check_interval(Duration::from_secs(3600));
        three_refused_at_once(&mock, &accounts).await;
        let events = take(&events);
        assert_eq!(exhausted_count(&events), 1, "{events:#?}");
        assert_eq!(
            events
                .iter()
                .filter(|event| matches!(event, ChatGptAccountEvent::Switched { .. }))
                .count(),
            1,
            "{events:#?}"
        );
    })
    .await;
}

#[tokio::test]
async fn a_retry_refused_by_requests_under_way_together_stays_quiet() {
    within(async {
        let mock = Mock::start().await;
        let (accounts, events) = pool(&mock);
        let accounts = accounts.with_status_check_interval(Duration::from_secs(3600));
        mock.expect([
            answer(PRIMARY, "/responses", 429, &usage_limit(unix_now() + 3600)),
            answer(SECONDARY, "/responses", 200, &turn("enc_0", "s")),
        ]);
        accounts
            .generate_text(&conversation(), &GenerationConfig::default())
            .await
            .unwrap();
        mock.expect([answer(
            PRIMARY,
            "/wham/usage",
            200,
            &usage_status(true, false),
        )]);
        assert_eq!(
            accounts.check_now().await[0].retry,
            Some(UsableReason::StatusCheck)
        );
        mock.take();
        take(&events);

        three_refused_at_once(&mock, &accounts).await;
        assert!(take(&events).is_empty());
        let status = &accounts.statuses()[0];
        assert!(status.exhausted && status.retry.is_none());
    })
    .await;
}

/// A request the first account accepted, whose response starts after a
/// later request's refusal, doesn't take the account back.
#[tokio::test]
async fn an_acceptance_older_than_a_refusal_leaves_the_account_aside() {
    within(async {
        let mock = Mock::start().await;
        let (accounts, events) = pool(&mock);
        let accounts = accounts.with_status_check_interval(Duration::from_secs(3600));
        let resets = unix_now() + 3600;
        mock.expect([
            answer(PRIMARY, "/responses", 200, &turn("enc_a", "a"))
                .after(Duration::from_millis(500)),
            answer(PRIMARY, "/responses", 429, &usage_limit(resets)),
            answer(SECONDARY, "/responses", 200, &turn("enc_b", "b")),
            answer(SECONDARY, "/responses", 200, &turn("enc_c", "c")),
        ]);
        let first = {
            let accounts = accounts.clone();
            tokio::spawn(async move {
                accounts
                    .generate_text(&conversation(), &GenerationConfig::default())
                    .await
            })
        };
        tokio::time::sleep(Duration::from_millis(100)).await;
        let second = accounts
            .generate_text(&conversation(), &GenerationConfig::default())
            .await
            .unwrap();
        assert_eq!(
            second.model_call_usage.account.as_deref(),
            Some("secondary")
        );
        let first = first.await.unwrap().unwrap();
        assert_eq!(first.model_call_usage.account.as_deref(), Some("primary"));
        assert!(accounts.statuses()[0].exhausted);

        // The next request goes straight to the second account.
        let third = accounts
            .generate_text(&conversation(), &GenerationConfig::default())
            .await
            .unwrap();
        assert_eq!(third.model_call_usage.account.as_deref(), Some("secondary"));
        let tried: Vec<String> = responses(&mock.take())
            .iter()
            .map(|seen| seen.account.clone())
            .collect();
        assert_eq!(tried, [PRIMARY, PRIMARY, SECONDARY, SECONDARY]);
        let events = take(&events);
        assert!(
            matches!(
                events[..],
                [
                    ChatGptAccountEvent::Exhausted { .. },
                    ChatGptAccountEvent::Switched { .. }
                ]
            ),
            "{events:#?}"
        );
        assert_eq!(mock.unanswered(), 0);
    })
    .await;
}

/// Both accounts exhausted, the first resetting in 10 minutes and the second
/// in 3 days, then 11 minutes pass, so the next request tries the first.
async fn both_exhausted_then_the_first_resets(mock: &Mock) -> ChatGptAccounts {
    let (accounts, _events) = pool(mock);
    let mut accounts = accounts.with_status_check_interval(Duration::from_secs(3600));
    let clock = Arc::new(Mutex::new(SystemTime::now()));
    accounts.clock = Some(clock.clone());
    let now = unix_now();
    mock.expect([
        answer(PRIMARY, "/responses", 429, &usage_limit(now + 600)),
        answer(SECONDARY, "/responses", 429, &usage_limit(now + 3 * 86_400)),
    ]);
    let error = accounts
        .generate_text(&conversation(), &GenerationConfig::default())
        .await
        .unwrap_err();
    assert!(error.is_usage_limit());
    mock.take();
    *clock.lock().unwrap() += Duration::from_secs(660);
    accounts
}

#[tokio::test]
async fn a_retry_that_fails_for_a_moment_returns_that_failure_and_is_tried_again() {
    within(async {
        let mock = Mock::start().await;
        let accounts = both_exhausted_then_the_first_resets(&mock).await;
        mock.expect([
            answer(
                PRIMARY,
                "/responses",
                500,
                r#"{"error":{"message":"An error occurred while processing your request.","type":"server_error"}}"#,
            ),
            answer(PRIMARY, "/responses", 200, &turn("enc_a", "primary")),
        ]);
        // As with one account, the server error, not a usage limit until
        // the second account's reset three days later.
        let error = accounts
            .generate_text(&conversation(), &GenerationConfig::default())
            .await
            .unwrap_err();
        assert!(!error.is_usage_limit() && error.is_retryable(), "{error}");
        assert!(matches!(
            error,
            Error::ProviderError {
                status: Some(500),
                ..
            }
        ));
        assert_eq!(
            accounts.statuses()[0].retry,
            Some(UsableReason::ResetTimePassed)
        );
        // The caller's retry tries the first account again.
        let response = accounts
            .generate_text(&conversation(), &GenerationConfig::default())
            .await
            .unwrap();
        assert_eq!(response.model_call_usage.account.as_deref(), Some("primary"));
        let tried: Vec<String> = responses(&mock.take())
            .iter()
            .map(|seen| seen.account.clone())
            .collect();
        assert_eq!(tried, [PRIMARY, PRIMARY]);
        assert!(!accounts.statuses()[0].exhausted);
    })
    .await;
}

#[tokio::test]
async fn a_retry_that_fails_for_good_returns_that_failure_and_waits_for_a_check() {
    within(async {
        let mock = Mock::start().await;
        let accounts = both_exhausted_then_the_first_resets(&mock).await;
        mock.expect([answer(
            PRIMARY,
            "/responses",
            403,
            r#"{"error":{"code":"permission_denied","message":"no"}}"#,
        )]);
        let error = accounts
            .generate_text(&conversation(), &GenerationConfig::default())
            .await
            .unwrap_err();
        assert!(matches!(
            error,
            Error::ProviderError {
                status: Some(403),
                ..
            }
        ));
        let status = &accounts.statuses()[0];
        assert!(status.exhausted && status.retry.is_none());
        // Until a check, requests fail at once with a usage limit.
        let error = accounts
            .generate_text(&conversation(), &GenerationConfig::default())
            .await
            .unwrap_err();
        assert!(error.is_usage_limit());
        assert_eq!(responses(&mock.take()).len(), 1);
    })
    .await;
}

/// A check whose answer comes after a newer refusal leaves the account aside.
#[tokio::test]
async fn a_check_older_than_a_refusal_leaves_the_account_aside() {
    within(async {
        let mock = Mock::start().await;
        let (accounts, events) = pool(&mock);
        let mut accounts = accounts.with_status_check_interval(Duration::from_secs(3600));
        let clock = Arc::new(Mutex::new(SystemTime::now()));
        accounts.clock = Some(clock.clone());
        let config = GenerationConfig::default();
        mock.expect([
            answer(PRIMARY, "/responses", 429, &usage_limit(unix_now() + 600)),
            answer(SECONDARY, "/responses", 200, &turn("enc_0", "s")),
        ]);
        accounts
            .generate_text(&conversation(), &config)
            .await
            .unwrap();
        mock.take();
        take(&events);

        // A check starts, and its answer (allowed) comes late.
        mock.expect([
            answer(PRIMARY, "/wham/usage", 200, &usage_status(true, false))
                .after(Duration::from_millis(500)),
        ]);
        let check = {
            let accounts = accounts.clone();
            tokio::spawn(async move { accounts.check_now().await })
        };
        tokio::time::sleep(Duration::from_millis(100)).await;

        // Meanwhile the reset time passes, and a request to the primary is
        // refused again.
        *clock.lock().unwrap() += Duration::from_secs(660);
        mock.expect([
            answer(PRIMARY, "/responses", 429, &usage_limit(unix_now() + 7200)),
            answer(SECONDARY, "/responses", 200, &turn("enc_1", "s")),
        ]);
        accounts
            .generate_text(&conversation(), &config)
            .await
            .unwrap();
        check.await.unwrap();

        // The check's answer is older than that refusal.
        assert_eq!(accounts.statuses()[0].retry, None);
        mock.expect([answer(SECONDARY, "/responses", 200, &turn("enc_2", "s"))]);
        accounts
            .generate_text(&conversation(), &config)
            .await
            .unwrap();
        let tried: Vec<String> = responses(&mock.take())
            .iter()
            .map(|seen| seen.account.clone())
            .collect();
        assert_eq!(tried, [PRIMARY, SECONDARY, SECONDARY]);
        assert_eq!(mock.unanswered(), 0);
    })
    .await;
}

fn all_exhausted_count(events: &[ChatGptAccountEvent]) -> usize {
    events
        .iter()
        .filter(|event| matches!(event, ChatGptAccountEvent::AllExhausted { .. }))
        .count()
}

/// Every account exhausted again, while a response of the account that came
/// back still streams, is announced again.
#[tokio::test]
async fn every_account_exhausted_again_is_announced_again() {
    within(async {
        let mock = Mock::start().await;
        let (accounts, events) = pool(&mock);
        let mut accounts = accounts.with_status_check_interval(Duration::from_secs(3600));
        let clock = Arc::new(Mutex::new(SystemTime::now()));
        accounts.clock = Some(clock.clone());
        let config = GenerationConfig::default();
        let now = unix_now();
        mock.expect([
            answer(PRIMARY, "/responses", 429, &usage_limit(now + 600)),
            answer(SECONDARY, "/responses", 429, &usage_limit(now + 3 * 86_400)),
        ]);
        accounts
            .generate_text(&conversation(), &config)
            .await
            .unwrap_err();
        assert_eq!(all_exhausted_count(&take(&events)), 1);

        // The primary's reset time passes, and it takes a long request back.
        *clock.lock().unwrap() += Duration::from_secs(660);
        mock.expect([answer(PRIMARY, "/responses", 200, &turn("enc_a", "a"))
            .ending_after(Duration::from_millis(500))]);
        let mut long = accounts
            .generate_stream(&conversation(), &config)
            .await
            .unwrap();
        assert!(matches!(
            take(&events)[..],
            [ChatGptAccountEvent::Usable { .. }]
        ));

        // Before that response ends, the primary is refused again.
        mock.expect([answer(
            PRIMARY,
            "/responses",
            429,
            &usage_limit(unix_now() + 3600),
        )]);
        let error = accounts
            .generate_text(&conversation(), &config)
            .await
            .unwrap_err();
        assert!(error.is_usage_limit(), "{error}");
        let events = take(&events);
        assert!(
            matches!(
                events[..],
                [
                    ChatGptAccountEvent::Exhausted { .. },
                    ChatGptAccountEvent::AllExhausted { .. }
                ]
            ),
            "{events:#?}"
        );
        while let Some(event) = long.next().await {
            event.unwrap();
        }
        assert_eq!(mock.unanswered(), 0);
    })
    .await;
}

/// A response accepted before every account was exhausted, ending after the
/// announcement, doesn't make the next request announce it again.
#[tokio::test]
async fn a_response_older_than_the_announcement_does_not_repeat_it() {
    within(async {
        let mock = Mock::start().await;
        let (accounts, events) = pool(&mock);
        let accounts = accounts.with_status_check_interval(Duration::from_secs(3600));
        let config = GenerationConfig::default();
        let now = unix_now();
        mock.expect([
            answer(PRIMARY, "/responses", 200, &turn("enc_a", "a"))
                .ending_after(Duration::from_millis(300)),
            answer(PRIMARY, "/responses", 429, &usage_limit(now + 7200)),
            answer(SECONDARY, "/responses", 429, &usage_limit(now + 3600)),
        ]);
        let mut long = accounts
            .generate_stream(&conversation(), &config)
            .await
            .unwrap();
        let error = accounts
            .generate_text(&conversation(), &config)
            .await
            .unwrap_err();
        assert!(error.is_usage_limit(), "{error}");
        assert_eq!(all_exhausted_count(&take(&events)), 1);
        while let Some(event) = long.next().await {
            event.unwrap();
        }

        // Requests still fail at once, and nobody hears it again.
        let error = accounts
            .generate_text(&conversation(), &config)
            .await
            .unwrap_err();
        assert!(error.is_usage_limit(), "{error}");
        assert_eq!(all_exhausted_count(&take(&events)), 0);
        assert_eq!(mock.unanswered(), 0);
    })
    .await;
}

/// Every account exhausted, then `renew` lets one serve again without a
/// response accepted (returning that account's id), and it's refused at
/// once. That's announced again, once.
async fn announced_again_after(renew: impl FnOnce(&ChatGptAccounts, &Mock) -> &'static str) {
    let mock = Mock::start().await;
    let (accounts, events) = pool(&mock);
    let accounts = accounts.with_status_check_interval(Duration::from_secs(3600));
    let config = GenerationConfig::default();
    let now = unix_now();
    mock.expect([
        answer(PRIMARY, "/responses", 429, &usage_limit(now + 3600)),
        answer(SECONDARY, "/responses", 429, &usage_limit(now + 7200)),
    ]);
    accounts
        .generate_text(&conversation(), &config)
        .await
        .unwrap_err();
    assert_eq!(all_exhausted_count(&take(&events)), 1);

    let renewed = renew(&accounts, &mock);
    mock.expect([answer(
        renewed,
        "/responses",
        429,
        &usage_limit(unix_now() + 3600),
    )]);
    for _ in 0..2 {
        let error = accounts
            .generate_text(&conversation(), &config)
            .await
            .unwrap_err();
        assert!(error.is_usage_limit(), "{error}");
    }
    let events = take(&events);
    assert_eq!(all_exhausted_count(&events), 1, "{events:#?}");
    assert_eq!(mock.unanswered(), 0);
}

#[tokio::test]
async fn every_account_exhausted_again_after_mark_usable_is_announced_once() {
    within(announced_again_after(|accounts, _| {
        accounts.mark_usable("primary").unwrap();
        PRIMARY
    }))
    .await;
}

#[tokio::test]
async fn every_account_exhausted_again_after_an_account_is_added_is_announced_once() {
    within(announced_again_after(|accounts, mock| {
        let mut list = accounts.accounts().to_vec();
        list.push(account("third", THIRD, &mock.url));
        accounts.set_accounts(list).unwrap();
        THIRD
    }))
    .await;
}

/// An account marked usable after a request's last refusal, before that
/// request gives up, is not announced as exhausted with the others, and
/// serves the next request.
#[tokio::test]
async fn an_account_marked_usable_as_a_request_gives_up_is_not_announced_exhausted() {
    within(async {
        let mock = Mock::start().await;
        let events: Events = Arc::default();
        let list: Arc<Mutex<Option<ChatGptAccounts>>> = Arc::default();
        let (recorded, marker) = (events.clone(), list.clone());
        let accounts = ChatGptAccounts::new([
            account("primary", PRIMARY, &mock.url),
            account("secondary", SECONDARY, &mock.url),
        ])
        .unwrap()
        .with_status_check_interval(Duration::from_secs(3600))
        .with_usage_url(format!("{}/wham/usage", mock.url))
        .with_observer(move |event| {
            recorded.lock().unwrap().push(event.clone());
            // The operator marks the primary usable as the secondary is
            // refused, after the request tried both.
            if matches!(event, ChatGptAccountEvent::Exhausted { account, .. } if account == "secondary")
            {
                let accounts = marker.lock().unwrap().clone();
                if let Some(accounts) = accounts {
                    accounts.mark_usable("primary").unwrap();
                }
            }
        });
        *list.lock().unwrap() = Some(accounts.clone());
        let config = GenerationConfig::default();
        let now = unix_now();
        mock.expect([
            answer(PRIMARY, "/responses", 429, &usage_limit(now + 3600)),
            answer(SECONDARY, "/responses", 429, &usage_limit(now + 7200)),
        ]);
        let error = accounts
            .generate_text(&conversation(), &config)
            .await
            .unwrap_err();
        assert!(error.is_usage_limit(), "{error}");
        let seen = take(&events);
        assert!(
            matches!(
                seen[..],
                [
                    ChatGptAccountEvent::Exhausted { .. },
                    ChatGptAccountEvent::Exhausted { .. },
                    ChatGptAccountEvent::Usable {
                        reason: UsableReason::MarkedUsable,
                        ..
                    }
                ]
            ),
            "{seen:#?}"
        );

        mock.expect([answer(PRIMARY, "/responses", 200, &turn("enc_a", "a"))]);
        let response = accounts
            .generate_text(&conversation(), &config)
            .await
            .unwrap();
        assert_eq!(response.model_call_usage.account.as_deref(), Some("primary"));

        // Nothing was announced, so every account exhausted now is news.
        mock.expect([answer(
            PRIMARY,
            "/responses",
            429,
            &usage_limit(unix_now() + 3600),
        )]);
        accounts
            .generate_text(&conversation(), &config)
            .await
            .unwrap_err();
        assert_eq!(all_exhausted_count(&take(&events)), 1);
        assert_eq!(mock.unanswered(), 0);
        // (The observer holds a clone of the list.)
        list.lock().unwrap().take();
    })
    .await;
}

/// A check whose answer comes after a trial of the account failed for good
/// leaves the account aside.
#[tokio::test]
async fn a_check_older_than_a_failed_trial_leaves_the_account_aside() {
    within(async {
        let mock = Mock::start().await;
        let (accounts, events) = pool(&mock);
        let mut accounts = accounts.with_status_check_interval(Duration::from_secs(3600));
        let clock = Arc::new(Mutex::new(SystemTime::now()));
        accounts.clock = Some(clock.clone());
        let config = GenerationConfig::default();
        mock.expect([
            answer(PRIMARY, "/responses", 429, &usage_limit(unix_now() + 600)),
            answer(SECONDARY, "/responses", 200, &turn("enc_0", "s")),
        ]);
        accounts
            .generate_text(&conversation(), &config)
            .await
            .unwrap();
        mock.take();
        take(&events);

        // A check starts, and its answer (allowed) comes late.
        mock.expect([
            answer(PRIMARY, "/wham/usage", 200, &usage_status(true, false))
                .after(Duration::from_millis(500)),
        ]);
        let check = {
            let accounts = accounts.clone();
            tokio::spawn(async move { accounts.check_now().await })
        };
        tokio::time::sleep(Duration::from_millis(100)).await;

        // Meanwhile the reset time passes, and trying the primary fails for
        // good.
        *clock.lock().unwrap() += Duration::from_secs(660);
        mock.expect([
            answer(
                PRIMARY,
                "/responses",
                403,
                r#"{"error":{"code":"permission_denied","message":"no"}}"#,
            ),
            answer(SECONDARY, "/responses", 200, &turn("enc_1", "s")),
        ]);
        accounts
            .generate_text(&conversation(), &config)
            .await
            .unwrap();
        check.await.unwrap();

        // The check's answer is older than that failure.
        assert_eq!(accounts.statuses()[0].retry, None);
        mock.expect([answer(SECONDARY, "/responses", 200, &turn("enc_2", "s"))]);
        accounts
            .generate_text(&conversation(), &config)
            .await
            .unwrap();
        let tried: Vec<String> = responses(&mock.take())
            .iter()
            .map(|seen| seen.account.clone())
            .collect();
        assert_eq!(tried, [PRIMARY, SECONDARY, SECONDARY]);
        assert_eq!(mock.unanswered(), 0);
    })
    .await;
}

/// Statuses read an account whose reset time passed as the next request
/// does, as one it tries.
#[tokio::test]
async fn statuses_show_an_account_whose_reset_time_passed_as_tried_next() {
    within(async {
        let mock = Mock::start().await;
        let (accounts, _events) = pool(&mock);
        let mut accounts = accounts.with_status_check_interval(Duration::from_secs(3600));
        let clock = Arc::new(Mutex::new(SystemTime::now()));
        accounts.clock = Some(clock.clone());
        mock.expect([
            answer(PRIMARY, "/responses", 429, &usage_limit(unix_now() + 600)),
            answer(SECONDARY, "/responses", 200, &turn("enc_b", "s")),
        ]);
        accounts
            .generate_text(&conversation(), &GenerationConfig::default())
            .await
            .unwrap();
        assert_eq!(accounts.statuses()[0].retry, None);
        *clock.lock().unwrap() += Duration::from_secs(660);
        let status = &accounts.statuses()[0];
        assert!(status.exhausted);
        assert_eq!(status.retry, Some(UsableReason::ResetTimePassed));
    })
    .await;
}

/// A reset time from a usage check past what a clock can hold sets nothing,
/// instead of failing the request, and one in milliseconds is capped.
#[tokio::test]
async fn a_reset_time_out_of_range_is_ignored_or_capped() {
    within(async {
        let mock = Mock::start().await;
        let (accounts, _events) = pool(&mock);
        let accounts = accounts.with_status_check_interval(Duration::from_secs(3600));
        mock.expect([
            answer(PRIMARY, "/responses", 429, &usage_limit(unix_now() + 3600)),
            answer(SECONDARY, "/responses", 200, &turn("enc_b", "s")),
        ]);
        accounts
            .generate_text(&conversation(), &GenerationConfig::default())
            .await
            .unwrap();
        let refused_until = accounts.statuses()[0].resets_at;
        let mut status: Value = serde_json::from_str(&usage_status(false, false)).unwrap();
        status["rate_limit"]["primary_window"]["reset_at"] = json!(u64::MAX);
        mock.expect([answer(PRIMARY, "/wham/usage", 200, &status.to_string())]);
        let statuses = accounts.check_now().await;
        assert!(statuses[0].exhausted && statuses[0].retry.is_none());
        assert_eq!(statuses[0].resets_at, refused_until);

        status["rate_limit"]["primary_window"]["reset_at"] = json!(unix_now() * 1000);
        mock.expect([answer(PRIMARY, "/wham/usage", 200, &status.to_string())]);
        let statuses = accounts.check_now().await;
        let latest =
            SystemTime::now() + crate::retry::MAX_SERVER_DELAY_HINT + Duration::from_secs(60);
        assert!(statuses[0].resets_at.is_some_and(|at| at <= latest));
    })
    .await;
}

/// A check interval too long to add to a clock means no checks, rather than
/// a failure at the first refusal.
#[tokio::test]
async fn an_interval_too_long_for_the_clock_never_checks() {
    within(async {
        let mock = Mock::start().await;
        let (accounts, _events) = pool(&mock);
        let accounts = accounts.with_status_check_interval(Duration::MAX);
        mock.expect([
            answer(PRIMARY, "/responses", 429, &usage_limit(unix_now() + 3600)),
            answer(SECONDARY, "/responses", 200, &turn("enc_b", "s")),
            answer(SECONDARY, "/responses", 200, &turn("enc_b2", "s")),
        ]);
        for _ in 0..2 {
            let response = accounts
                .generate_text(&conversation(), &GenerationConfig::default())
                .await
                .unwrap();
            assert_eq!(
                response.model_call_usage.account.as_deref(),
                Some("secondary")
            );
        }
        assert!(mock.take().iter().all(|seen| seen.method == "POST"));
    })
    .await;
}

fn using_credits_events(events: &[ChatGptAccountEvent]) -> Vec<&ChatGptAccountEvent> {
    events
        .iter()
        .filter(|event| matches!(event, ChatGptAccountEvent::UsingCredits { .. }))
        .collect()
}

/// The usage endpoint after a manual reset, with the weekly window back at 1%,
/// credits unchanged, one reset left.
fn usage_after_reset() -> String {
    json!({
        "plan_type": "pro",
        "rate_limit": {"allowed": true, "limit_reached": false,
            "primary_window": {"used_percent": 1, "limit_window_seconds": 604800,
                "reset_after_seconds": 600000, "reset_at": unix_now() + 600_000},
            "secondary_window": null},
        "credits": {"has_credits": true, "unlimited": false, "balance": "34571.40"},
        "spend_control": {"reached": false},
        "rate_limit_reached_type": null,
        "rate_limit_reset_credits": {"available_count": 1},
    })
    .to_string()
}

/// `count` requests started in the background, to the next answers
/// scripted for the first account.
fn started_now(
    accounts: &ChatGptAccounts,
    count: usize,
) -> Vec<tokio::task::JoinHandle<GenerationResponse>> {
    (0..count)
        .map(|_| {
            let accounts = accounts.clone();
            tokio::spawn(async move {
                accounts
                    .generate_text(&conversation(), &GenerationConfig::default())
                    .await
                    .unwrap()
            })
        })
        .collect()
}

/// The production sequence. Agents' responses report the weekly window used
/// up with credits (one without credits headers), the operator presses a
/// reset, and responses to requests accepted before it end afterwards.
#[tokio::test]
async fn drawing_on_credits_is_reported_once_and_older_headers_never_report_it_again() {
    within(async {
        let mock = Mock::start().await;
        let (accounts, events) = pool(&mock);
        let accounts = accounts.with_status_check_interval(Duration::from_secs(3600));
        let ms = Duration::from_millis;

        // Three requests at once, and their responses end in another order than
        // they were accepted, and one has no credits headers.
        mock.expect([
            answer(PRIMARY, "/responses", 200, &turn("enc_1", "a"))
                .weekly("100", Some("34571.50"))
                .ending_after(ms(300)),
            answer(PRIMARY, "/responses", 200, &turn("enc_2", "b"))
                .weekly("100", None)
                .ending_after(ms(150)),
            answer(PRIMARY, "/responses", 200, &turn("enc_3", "c")).weekly("100", Some("34571.40")),
        ]);
        for handle in started_now(&accounts, 3) {
            let response = handle.await.unwrap();
            assert_eq!(
                response.model_call_usage.account.as_deref(),
                Some("primary")
            );
        }
        let reported = take(&events);
        assert_eq!(using_credits_events(&reported).len(), 1, "{reported:#?}");
        let status = &accounts.statuses()[0];
        assert!(status.drawing_credits && status.using_credits());
        assert!(!status.exhausted);

        // Two more requests succeed while the window is exhausted. The
        // operator triggers a reset and usage is read. A newer request
        // reports the window at 1% and finishes before both older requests.
        mock.expect([
            answer(PRIMARY, "/responses", 200, &turn("enc_4", "d"))
                .weekly("100", Some("34571.40"))
                .ending_after(ms(600)),
            answer(PRIMARY, "/responses", 200, &turn("enc_5", "e"))
                .weekly("100", Some("34571.40"))
                .ending_after(ms(700)),
            answer(PRIMARY, "/wham/usage", 200, &usage_after_reset()),
            answer(PRIMARY, "/responses", 200, &turn("enc_6", "f")).weekly("1", Some("34571.40")),
        ]);
        let older = started_now(&accounts, 2);
        tokio::time::sleep(ms(150)).await;
        let checked = accounts.read_usage("primary").await.unwrap();
        assert_eq!(checked.reset_credits_available, Some(1));
        assert!(!accounts.statuses()[0].drawing_credits);
        let fresh = accounts
            .generate_text(&conversation(), &GenerationConfig::default())
            .await
            .unwrap();
        assert_eq!(fresh.model_call_usage.account.as_deref(), Some("primary"));
        for handle in older {
            let response = handle.await.unwrap();
            // The call still reports its own (older) usage.
            let usage = response.model_call_usage.plan_usage.unwrap();
            assert_eq!(usage.primary.unwrap().used_percent, 100.0);
        }
        let reported = take(&events);
        assert!(using_credits_events(&reported).is_empty(), "{reported:#?}");
        let status = &accounts.statuses()[0];
        assert!(!status.drawing_credits);
        // The account's plan usage is the newest response's.
        let usage = status.plan_usage.as_ref().unwrap();
        assert_eq!(usage.primary.as_ref().unwrap().used_percent, 1.0);
        assert_eq!(mock.unanswered(), 0);

        // The window used up again, a new episode, reported once. Headers
        // without credits keep the last ones known, as in Codex.
        mock.expect([
            answer(PRIMARY, "/responses", 200, &turn("enc_7", "g")).weekly("100", Some("34500")),
            answer(PRIMARY, "/responses", 200, &turn("enc_8", "h")).weekly("100", None),
        ]);
        for _ in 0..2 {
            accounts
                .generate_text(&conversation(), &GenerationConfig::default())
                .await
                .unwrap();
        }
        assert_eq!(
            using_credits_events(&take(&events)),
            [&ChatGptAccountEvent::UsingCredits {
                account: "primary".into(),
                balance: Some("34500".into()),
            }]
        );
        let status = &accounts.statuses()[0];
        assert!(status.drawing_credits);
        let credits = status.plan_usage.as_ref().unwrap().credits.as_ref();
        assert_eq!(credits.unwrap().balance.as_deref(), Some("34500"));
    })
    .await;
}

#[tokio::test]
async fn check_now_and_mark_usable_end_drawing_on_credits() {
    within(async {
        let mock = Mock::start().await;
        let (accounts, events) = pool(&mock);
        let accounts = accounts.with_status_check_interval(Duration::from_secs(3600));
        let ms = Duration::from_millis;
        mock.expect([
            answer(PRIMARY, "/responses", 200, &turn("enc_1", "a")).weekly("100", Some("34571.50"))
        ]);
        accounts
            .generate_text(&conversation(), &GenerationConfig::default())
            .await
            .unwrap();
        assert_eq!(using_credits_events(&take(&events)).len(), 1);
        mock.take();

        // check_now reads an account drawing on credits too, though it is
        // not set aside, and an older response ending afterwards changes nothing.
        mock.expect([
            answer(PRIMARY, "/responses", 200, &turn("enc_2", "b"))
                .weekly("100", Some("34571.50"))
                .ending_after(ms(400)),
            answer(PRIMARY, "/wham/usage", 200, &usage_after_reset()),
        ]);
        let older = started_now(&accounts, 1);
        tokio::time::sleep(ms(100)).await;
        let statuses = accounts.check_now().await;
        assert!(!statuses[0].drawing_credits);
        assert_eq!(
            statuses[0].usage.as_ref().unwrap().reset_credits_available,
            Some(1)
        );
        for handle in older {
            handle.await.unwrap();
        }
        assert!(take(&events).is_empty());
        assert!(!accounts.statuses()[0].drawing_credits);
        let seen = mock.take();
        assert!(
            seen.iter()
                .any(|seen| seen.method == "GET" && seen.account == PRIMARY)
        );

        // Drawing again, then the operator marks it usable after a reset,
        // while an older request is under way.
        mock.expect([
            answer(PRIMARY, "/responses", 200, &turn("enc_3", "c")).weekly("100", Some("34571")),
            answer(PRIMARY, "/responses", 200, &turn("enc_4", "d"))
                .weekly("100", Some("34571"))
                .ending_after(ms(400)),
        ]);
        accounts
            .generate_text(&conversation(), &GenerationConfig::default())
            .await
            .unwrap();
        assert_eq!(using_credits_events(&take(&events)).len(), 1);
        let older = started_now(&accounts, 1);
        tokio::time::sleep(ms(100)).await;
        accounts.mark_usable("primary").unwrap();
        assert!(!accounts.statuses()[0].drawing_credits);
        for handle in older {
            handle.await.unwrap();
        }
        assert!(take(&events).is_empty());
        assert!(!accounts.statuses()[0].drawing_credits);
        assert_eq!(mock.unanswered(), 0);
    })
    .await;
}

const THIRD: &str = "acct-third";

/// How many snapshots of the list there are.
fn snapshots(accounts: &ChatGptAccounts) -> usize {
    let mut count = 1;
    let mut snapshot = &*accounts.snapshots;
    while let Some(next) = snapshot.next.get() {
        count += 1;
        snapshot = next;
    }
    count
}

#[test]
fn a_long_history_of_snapshots_is_dropped_without_recursing() {
    let head = Snapshot::new([]);
    let mut tail = &head;
    for _ in 0..300_000 {
        let _ = tail.next.set(Box::new(Snapshot::new([])));
        tail = tail.next.get().unwrap();
    }
    drop(head);
}

fn labels(accounts: &ChatGptAccounts) -> Vec<String> {
    accounts.statuses().into_iter().map(|s| s.label).collect()
}

#[tokio::test]
async fn an_edited_list_serves_the_next_request_and_each_account_keeps_its_state() {
    within(async {
        let mock = Mock::start().await;
        let (accounts, _events) = pool(&mock);
        let accounts = accounts.with_status_check_interval(Duration::from_secs(3600));
        // A clone, as the agents' clients are, sees the edit.
        let editor = accounts.clone();
        let config = GenerationConfig::default();
        let mut conversation = conversation();

        // The primary is set aside, and the secondary serves.
        mock.expect([
            answer(PRIMARY, "/responses", 429, &usage_limit(unix_now() + 3600)),
            answer(SECONDARY, "/responses", 200, &turn("enc_b", "one")),
        ]);
        let response = accounts
            .generate_text(&conversation, &config)
            .await
            .unwrap();
        conversation.add_assistant_message_from_response(response);
        mock.take();

        // The secondary goes first, the primary second, and a third joins.
        let url = &mock.url;
        editor
            .set_accounts([
                account("secondary", SECONDARY, url),
                account("primary", PRIMARY, url),
                account("third", THIRD, url),
            ])
            .unwrap();
        assert_eq!(labels(&accounts), ["secondary", "primary", "third"]);
        assert_eq!(
            accounts
                .accounts()
                .iter()
                .map(|a| a.label())
                .collect::<Vec<_>>(),
            ["secondary", "primary", "third"]
        );
        // The primary is still set aside, the secondary is still the one in use.
        let statuses = accounts.statuses();
        assert!(statuses[1].exhausted && !statuses[0].exhausted && !statuses[2].exhausted);
        assert_eq!(accounts.active_account().as_deref(), Some("secondary"));
        // An edit that changes nothing adds no snapshot.
        let before = snapshots(&accounts);
        editor
            .set_accounts([
                account("secondary", SECONDARY, url),
                account("primary", PRIMARY, url),
                account("third", THIRD, url),
            ])
            .unwrap();
        assert_eq!(snapshots(&accounts), before);
        // A list that fails to build changes nothing.
        assert!(editor.set_accounts([]).is_err());
        assert!(
            editor
                .set_accounts([account("a", "one", url), account("b", "one", url)])
                .is_err()
        );
        assert_eq!(labels(&accounts), ["secondary", "primary", "third"]);

        // The secondary still gets the reasoning it produced.
        conversation.add_user_message("Go on.");
        mock.expect([answer(SECONDARY, "/responses", 200, &turn("enc_b2", "two"))]);
        let response = accounts
            .generate_text(&conversation, &config)
            .await
            .unwrap();
        conversation.add_assistant_message_from_response(response);
        assert_eq!(replayed(&mock.take()[0]), (vec!["enc_b".to_string()], None));

        // Without the secondary, the next account serves, and gets none of
        // its reasoning. The primary is still aside, so it is the third.
        editor
            .set_accounts([
                account("primary", PRIMARY, url),
                account("third", THIRD, url),
            ])
            .unwrap();
        assert_eq!(labels(&accounts), ["primary", "third"]);
        assert_eq!(accounts.active_account(), None);
        conversation.add_user_message("And then?");
        mock.expect([answer(THIRD, "/responses", 200, &turn("enc_c", "three"))]);
        let response = accounts
            .generate_text(&conversation, &config)
            .await
            .unwrap();
        assert_eq!(response.model_call_usage.account.as_deref(), Some("third"));
        assert_eq!(replayed(&mock.take()[0]), (vec![], None));

        // The same label signing in as another account starts clean.
        editor
            .set_accounts([
                account("primary", "acct-other", url),
                account("third", THIRD, url),
            ])
            .unwrap();
        assert!(!accounts.statuses()[0].exhausted);
        assert_eq!(mock.unanswered(), 0);
    })
    .await;
}

/// Writes a Codex `auth.json` for `account_id` at `path`.
fn write_auth(path: &std::path::Path, account_id: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let auth = json!({"auth_mode": "chatgpt", "tokens": {
        "access_token": fresh_jwt(),
        "refresh_token": format!("refresh-{account_id}"),
        "account_id": account_id,
    }});
    std::fs::write(path, auth.to_string()).unwrap();
}

/// An account loaded from the Codex file at `path`, sending to `url`.
fn file_account(label: &str, path: &std::path::Path, url: &str) -> ChatGptAccount {
    let file = CodexAuthFile::load(path).unwrap();
    let mut client = file
        .openai_client()
        .unwrap()
        .with_base_url(url)
        .with_oauth_token_url(format!("{url}/token"));
    client.http_client = crate::providers::http_client_builder()
        .no_proxy()
        .build()
        .unwrap();
    ChatGptAccount::new(label, client).with_file(&file)
}

fn token_revoked() -> String {
    json!({"error": {"code": "token_revoked", "message": "Your authentication token has been invalidated."}})
        .to_string()
}

#[tokio::test]
async fn a_list_that_follows_files_signs_in_as_the_account_a_file_now_holds() {
    within(async {
        let mock = Mock::start().await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("login").join("auth.json");
        write_auth(&path, PRIMARY);
        let events: Events = Arc::default();
        let recorded = events.clone();
        let accounts = ChatGptAccounts::new([file_account("login", &path, &mock.url)])
            .unwrap()
            .with_file_following()
            .with_observer(move |event| recorded.lock().unwrap().push(event.clone()));
        let config = GenerationConfig::default();
        let mut conversation = conversation();

        mock.expect([answer(PRIMARY, "/responses", 200, &turn("enc_a", "one"))]);
        let response = accounts
            .generate_text(&conversation, &config)
            .await
            .unwrap();
        conversation.add_assistant_message_from_response(response);
        conversation.add_user_message("Go on.");
        mock.take();

        // `codex login` to another account, between two requests, and the next
        // request signs in as that one, without the first one's reasoning.
        write_auth(&path, SECONDARY);
        mock.expect([answer(SECONDARY, "/responses", 200, &turn("enc_b", "two"))]);
        let response = accounts
            .generate_text(&conversation, &config)
            .await
            .unwrap();
        conversation.add_assistant_message_from_response(response);
        let seen = mock.take();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].account, SECONDARY);
        assert_eq!(replayed(&seen[0]), (vec![], None));
        assert_eq!(
            take(&events),
            [ChatGptAccountEvent::SignInChanged {
                account: "login".into()
            }]
        );
        assert_eq!(labels(&accounts), ["login"]);
        assert_eq!(accounts.active_account().as_deref(), Some("login"));

        // The request in flight when the login changes is rejected with a
        // revoked token, and goes once more to the account the file holds.
        conversation.add_user_message("And then?");
        mock.expect([
            answer(SECONDARY, "/responses", 401, &token_revoked())
                .after(Duration::from_millis(300)),
            answer(PRIMARY, "/responses", 200, &turn("enc_a2", "three")),
        ]);
        let changing = {
            let path = path.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(80)).await;
                write_auth(&path, PRIMARY);
            })
        };
        let response = accounts
            .generate_text(&conversation, &config)
            .await
            .unwrap();
        changing.await.unwrap();
        assert_eq!(text(&response), "three");
        let seen = mock.take();
        let tried: Vec<&str> = seen.iter().map(|seen| seen.account.as_str()).collect();
        assert_eq!(tried, [SECONDARY, PRIMARY]);
        assert_eq!(replayed(&seen[1]), (vec![], None));
        assert_eq!(
            take(&events),
            [ChatGptAccountEvent::SignInChanged {
                account: "login".into()
            }]
        );
        assert_eq!(mock.unanswered(), 0);
    })
    .await;
}

#[tokio::test]
async fn a_rejection_stands_unless_the_file_holds_another_account_the_list_may_use() {
    within(async {
        let mock = Mock::start().await;
        let dir = tempfile::tempdir().unwrap();
        let (first, second) = (
            dir.path().join("a/auth.json"),
            dir.path().join("b/auth.json"),
        );
        write_auth(&first, PRIMARY);
        write_auth(&second, SECONDARY);
        let config = GenerationConfig::default();

        // Not asked to follow, the file changes, and the rejection is the error.
        let accounts = ChatGptAccounts::new([file_account("login", &first, &mock.url)]).unwrap();
        write_auth(&first, THIRD);
        mock.expect([answer(PRIMARY, "/responses", 401, &token_revoked())]);
        let error = accounts
            .generate_text(&conversation(), &config)
            .await
            .unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Authentication);
        assert_eq!(mock.take().len(), 1);

        // Following, but the file holds the account of another entry of the
        // list, so it is not used, and the rejection is the error.
        write_auth(&first, PRIMARY);
        let accounts = ChatGptAccounts::new([
            file_account("first", &first, &mock.url),
            file_account("second", &second, &mock.url),
        ])
        .unwrap()
        .with_file_following();
        write_auth(&first, SECONDARY);
        mock.expect([answer(PRIMARY, "/responses", 401, &token_revoked())]);
        let error = accounts
            .generate_text(&conversation(), &config)
            .await
            .unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Authentication);
        assert_eq!(mock.take().len(), 1);
        assert_eq!(labels(&accounts), ["first", "second"]);
        assert_eq!(mock.unanswered(), 0);
    })
    .await;
}

#[tokio::test]
async fn two_requests_rejected_together_replace_the_sign_in_once() {
    within(async {
        let mock = Mock::start().await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("login").join("auth.json");
        write_auth(&path, PRIMARY);
        let events: Events = Arc::default();
        let recorded = events.clone();
        let accounts = ChatGptAccounts::new([file_account("login", &path, &mock.url)])
            .unwrap()
            .with_file_following()
            .with_observer(move |event| recorded.lock().unwrap().push(event.clone()));
        let config = GenerationConfig::default();
        let conversation = conversation();
        let slow = Duration::from_millis(300);
        mock.expect([
            answer(PRIMARY, "/responses", 401, &token_revoked()).after(slow),
            answer(PRIMARY, "/responses", 401, &token_revoked()).after(slow),
            answer(SECONDARY, "/responses", 200, &turn("enc_b", "one")),
            answer(SECONDARY, "/responses", 200, &turn("enc_c", "two")),
        ]);
        let login_again = async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            write_auth(&path, SECONDARY);
        };
        let (first, second, ()) = tokio::join!(
            accounts.generate_text(&conversation, &config),
            accounts.generate_text(&conversation, &config),
            login_again
        );
        first.unwrap();
        second.unwrap();
        // Both went on to the account the file holds, which replaced the
        // entry once.
        let tried: Vec<String> = mock.take().into_iter().map(|seen| seen.account).collect();
        assert_eq!(tried, [PRIMARY, PRIMARY, SECONDARY, SECONDARY]);
        assert_eq!(
            take(&events),
            [ChatGptAccountEvent::SignInChanged {
                account: "login".into()
            }]
        );
        assert_eq!(labels(&accounts), ["login"]);
    })
    .await;
}

#[tokio::test]
async fn a_file_is_read_once_per_rejected_request_and_when_its_entry_is_set_aside() {
    within(async {
        let mock = Mock::start().await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("login").join("auth.json");
        write_auth(&path, PRIMARY);
        let accounts = ChatGptAccounts::new([file_account("login", &path, &mock.url)])
            .unwrap()
            .with_file_following();
        let config = GenerationConfig::default();

        // A file that flips while a request is rejected sends it once more,
        // not once for each flip.
        let slow = Duration::from_millis(250);
        mock.expect([
            answer(PRIMARY, "/responses", 401, &token_revoked()).after(slow),
            answer(SECONDARY, "/responses", 401, &token_revoked()).after(slow),
            answer(PRIMARY, "/responses", 200, &turn("enc_a", "unused")),
        ]);
        let flipping = async {
            for (wait, account) in [(80, SECONDARY), (300, PRIMARY)] {
                tokio::time::sleep(Duration::from_millis(wait)).await;
                write_auth(&path, account);
            }
        };
        let asking = conversation();
        let (result, ()) = tokio::join!(accounts.generate_text(&asking, &config), flipping);
        assert_eq!(result.unwrap_err().kind(), ErrorKind::Authentication);
        let tried: Vec<String> = mock.take().into_iter().map(|seen| seen.account).collect();
        assert_eq!(tried, [PRIMARY, SECONDARY]);
        mock.script.lock().unwrap().clear();

        // The entry is used up, and the operator signs in as another
        // account, so the next request goes to it, with no wait for a reset.
        write_auth(&path, PRIMARY);
        mock.expect([answer(
            PRIMARY,
            "/responses",
            429,
            &usage_limit(unix_now() + 3600),
        )]);
        let error = accounts
            .generate_text(&conversation(), &config)
            .await
            .unwrap_err();
        assert!(error.is_usage_limit());
        mock.take();
        write_auth(&path, THIRD);
        mock.expect([answer(THIRD, "/responses", 200, &turn("enc_c", "back"))]);
        let response = accounts
            .generate_text(&conversation(), &config)
            .await
            .unwrap();
        assert_eq!(text(&response), "back");
        assert!(!accounts.statuses()[0].exhausted);
    })
    .await;
}

#[tokio::test]
async fn reasoning_from_before_the_process_is_never_handed_to_another_account() {
    within(async {
        let mock = Mock::start().await;
        let (accounts, _events) = pool(&mock);
        let accounts = accounts.with_status_check_interval(Duration::from_secs(3600));
        let config = GenerationConfig::default();
        let mut conversation = conversation();
        conversation.add_assistant_message_with_reasoning(
            "Earlier.",
            ReasoningArtifact::OpenAIEncryptedReasoning {
                items: vec![crate::reasoning::OpenAIReasoningItem {
                    encrypted_content: "enc_old".into(),
                    summaries: None,
                    id: None,
                }],
            },
        );
        conversation.add_user_message("Go on.");

        // It belongs to the primary, which gets it.
        mock.expect([answer(PRIMARY, "/responses", 200, &turn("enc_a", "one"))]);
        accounts
            .generate_text(&conversation, &config)
            .await
            .unwrap();
        assert_eq!(replayed(&mock.take()[0]).0, ["enc_old"]);

        // Without the primary, no account gets it.
        let url = &mock.url;
        accounts
            .set_accounts([account("secondary", SECONDARY, url)])
            .unwrap();
        mock.expect([answer(SECONDARY, "/responses", 200, &turn("enc_b", "two"))]);
        accounts
            .generate_text(&conversation, &config)
            .await
            .unwrap();
        assert_eq!(replayed(&mock.take()[0]).0, Vec::<String>::new());
    })
    .await;
}

/// Failover stays inside the ChatGPT login. An API key beside the account
/// list is never tried, whether the request names the login or takes it as
/// the default, also once every account is used up.
#[tokio::test]
async fn failover_never_moves_a_request_to_the_api_key() {
    within(async {
        let mock = Mock::start().await;
        let key_server = Mock::start().await;
        let (accounts, _events) = pool(&mock);
        let accounts = accounts.with_status_check_interval(Duration::from_secs(3600));
        let client = LLMClient::new()
            .with_openai_client(OpenAIClient::new("sk-beside").with_base_url(&key_server.url))
            .with_chatgpt_accounts(accounts);
        let key_default = client
            .clone()
            .with_openai_default_route(OpenAIRoute::ApiKey);
        let mut on_login = conversation();
        on_login.model = on_login
            .model
            .clone()
            .with_openai_route(OpenAIRoute::ChatGpt);
        let now = unix_now();
        mock.expect([
            answer(PRIMARY, "/responses", 429, &usage_limit(now + 7200)),
            answer(
                SECONDARY,
                "/responses",
                200,
                &turn("enc_b", "from secondary"),
            ),
            answer(SECONDARY, "/responses", 429, &usage_limit(now + 3600)),
        ]);
        let served = client
            .generate_text(&conversation(), GenerationConfig::default())
            .await
            .unwrap();
        assert_eq!(
            served.model_call_usage.account.as_deref(),
            Some("secondary")
        );
        let error = key_default
            .generate_text(&on_login, GenerationConfig::default())
            .await
            .unwrap_err();
        assert!(error.is_usage_limit(), "{error}");
        for (sent_by, conversation) in [(&client, conversation()), (&key_default, on_login)] {
            let error = sent_by
                .generate_text(&conversation, GenerationConfig::default())
                .await
                .unwrap_err();
            assert!(error.is_usage_limit(), "{error}");
        }
        let tried: Vec<String> = responses(&mock.take())
            .iter()
            .map(|seen| seen.account.clone())
            .collect();
        assert_eq!(tried, [PRIMARY, SECONDARY, SECONDARY]);
        assert!(key_server.take().is_empty());
        assert_eq!(mock.unanswered(), 0);
    })
    .await;
}

/// An account with an API key is refused also while its credentials are
/// locked, as a refresh locks them.
#[tokio::test]
async fn an_api_key_is_refused_while_its_credentials_are_locked() {
    let key = OpenAIClient::new("sk-locked");
    let held = key.auth.write().await;
    let refused = ChatGptAccounts::new([ChatGptAccount::new("key", key.clone())]).unwrap_err();
    assert!(refused.to_string().contains("uses an API key"), "{refused}");
    let accounts =
        ChatGptAccounts::new([account("primary", PRIMARY, "http://127.0.0.1:9")]).unwrap();
    let refused = accounts
        .set_accounts([ChatGptAccount::new("key", key.clone())])
        .unwrap_err();
    assert!(refused.to_string().contains("uses an API key"), "{refused}");
    assert_eq!(accounts.accounts()[0].label(), "primary");
    drop(held);
}

/// A request that moves to another account mid-stream goes there with the
/// OpenAI settings of the clone that sent it, and a clone without settings
/// sends none, whatever the clone that installed the list set.
#[tokio::test]
async fn a_request_moved_mid_stream_keeps_its_senders_settings() {
    within(async {
        let mock = Mock::start().await;
        let (accounts, _events) = pool(&mock);
        let accounts = accounts.with_status_check_interval(Duration::from_secs(3600));
        let installer = LLMClient::new()
            .with_chatgpt_accounts(accounts)
            .with_openai_user_agent("installer/1");
        let plain = LLMClient::new().with_chatgpt_accounts(installer.chatgpt_accounts().unwrap().clone());
        let mover = plain.clone().with_openai_user_agent("mover/1").with_openai_originator("mover");
        let failed = sse(&[
            json!({"type": "response.created", "response": {"model": "gpt-6-astra"}}),
            json!({"type": "response.failed", "response": {"status": "failed",
                "error": {"code": "usage_limit_reached", "message": "The usage limit has been reached"}}}),
        ]);
        mock.expect([
            answer(PRIMARY, "/responses", 200, &failed),
            answer(SECONDARY, "/responses", 200, &turn("enc_b", "secondary")),
        ]);
        let mut stream = mover
            .generate_stream(&conversation(), GenerationConfig::default())
            .await
            .unwrap();
        let mut end = None;
        while let Some(event) = stream.next().await {
            if let StreamEvent::End(response) = event.unwrap() {
                end = Some(response);
            }
        }
        assert_eq!(end.unwrap().model_call_usage.account.as_deref(), Some("secondary"));
        let seen = responses(&mock.take()).into_iter().cloned().collect::<Vec<_>>();
        assert_eq!(seen.len(), 2);
        for seen in &seen {
            assert_eq!(seen.header("user-agent").as_deref(), Some("mover/1"));
            assert_eq!(seen.header("originator").as_deref(), Some("mover"));
        }
        assert_eq!(seen[1].account, SECONDARY);

        mock.expect([answer(SECONDARY, "/responses", 200, &turn("enc_c", "plain"))]);
        plain
            .generate_text(&conversation(), GenerationConfig::default())
            .await
            .unwrap();
        let seen = responses(&mock.take()).into_iter().cloned().collect::<Vec<_>>();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].header("user-agent"), None);
        assert_eq!(seen[0].header("originator"), None);
    })
    .await;
}

/// An entry `set_accounts` discards for one already listed is dropped after
/// the list's lock, so what its drop runs can use the list.
#[test]
fn a_discarded_entry_is_dropped_outside_the_lock() {
    struct Reenters(ChatGptAccounts);
    impl crate::providers::openai::OpenAIRequestHook for Reenters {}
    impl Drop for Reenters {
        fn drop(&mut self) {
            let _ = self.0.statuses();
        }
    }
    let accounts =
        ChatGptAccounts::new([account("primary", PRIMARY, "http://127.0.0.1:9")]).unwrap();
    let (done, finished) = std::sync::mpsc::channel();
    let list = accounts.clone();
    std::thread::spawn(move || {
        let hooked = OpenAIClient::new_chatgpt_oauth(&fresh_jwt(), None, PRIMARY)
            .with_request_hook(Some(Arc::new(Reenters(list.clone()))));
        list.set_accounts([ChatGptAccount::new("primary", hooked)])
            .unwrap();
        done.send(()).unwrap();
    });
    finished
        .recv_timeout(Duration::from_secs(10))
        .expect("set_accounts returned");
    assert_eq!(accounts.accounts().len(), 1);
}
