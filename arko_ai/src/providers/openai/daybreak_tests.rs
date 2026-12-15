//! Daybreak on the ChatGPT login, checked against a local server that plays
//! the catalog and the Responses API: which program each request names,
//! when the catalog is fetched, and that a slow or failed catalog doesn't
//! hold a request up past its timeout.

use super::super::oauth_recovery_tests::{api_key_client, client, completed_response};
use super::*;
use crate::{
    config::GenerationConfig, conversation::Conversation, model::Model, providers::ProviderClient,
};
use futures::StreamExt;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// One request the server got.
#[derive(Debug, Clone)]
struct Seen {
    /// Its request line and headers.
    head: String,
    body: Option<Value>,
}

impl Seen {
    fn is_catalog(&self) -> bool {
        self.head.starts_with("GET /models")
    }

    fn header(&self, name: &str) -> Option<String> {
        self.head.lines().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.trim()
                .eq_ignore_ascii_case(name)
                .then(|| value.trim().to_string())
        })
    }

    /// The request's `access_programs`, `None` when it sent none.
    fn access_programs(&self) -> Option<Value> {
        self.body.as_ref()?.get("access_programs").cloned()
    }
}

/// How the server answers the catalog.
#[derive(Clone)]
enum Answer {
    Catalog(Value, Option<&'static str>),
    Status(u16),
    /// Answers after this long.
    Slow(Duration, Value),
    /// The catalog with its ETag the first time, then this status.
    Then(Value, &'static str, u16),
}

struct Server {
    url: String,
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl Server {
    /// Answers the catalog with `catalog` and every Responses request with a
    /// completed turn, with `models_etag` as its `X-Models-Etag`.
    async fn start(catalog: Answer, models_etag: Option<&'static str>) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let seen: Arc<Mutex<Vec<Seen>>> = Arc::default();
        let kept = seen.clone();
        let catalogs = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let (seen, catalog, catalogs) = (kept.clone(), catalog.clone(), catalogs.clone());
                tokio::spawn(async move {
                    let Some(request) = read(&mut socket).await else {
                        return;
                    };
                    let catalog_request = request.is_catalog();
                    lock(&seen).push(request);
                    let (status, body, etag, kind) = if catalog_request {
                        match catalog {
                            Answer::Catalog(body, etag) => {
                                (200, body.to_string(), etag, "application/json")
                            }
                            Answer::Status(status) => {
                                (status, "{}".to_string(), None, "application/json")
                            }
                            Answer::Slow(wait, body) => {
                                tokio::time::sleep(wait).await;
                                (200, body.to_string(), None, "application/json")
                            }
                            Answer::Then(body, etag, status) => {
                                if catalogs.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                                    (200, body.to_string(), Some(etag), "application/json")
                                } else {
                                    (status, "{}".to_string(), None, "application/json")
                                }
                            }
                        }
                    } else {
                        let event =
                            json!({"type": "response.completed", "response": completed_response()});
                        (200, format!("data: {event}\n\n"), None, "text/event-stream")
                    };
                    let mut head = format!(
                        "HTTP/1.1 {status} OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n",
                        body.len()
                    );
                    if let Some(etag) = etag {
                        head.push_str(&format!("ETag: {etag}\r\n"));
                    }
                    if let (false, Some(etag)) = (catalog_request, models_etag) {
                        head.push_str(&format!("X-Models-Etag: {etag}\r\n"));
                    }
                    let _ = socket
                        .write_all(format!("{head}\r\n{body}").as_bytes())
                        .await;
                });
            }
        });
        Self { url, seen }
    }

    fn seen(&self) -> Vec<Seen> {
        lock(&self.seen).clone()
    }

    fn catalogs(&self) -> usize {
        self.seen().iter().filter(|seen| seen.is_catalog()).count()
    }

    fn responses(&self) -> Vec<Seen> {
        self.seen()
            .into_iter()
            .filter(|seen| !seen.is_catalog())
            .collect()
    }
}

async fn read(socket: &mut tokio::net::TcpStream) -> Option<Seen> {
    let mut bytes = Vec::new();
    loop {
        let mut chunk = [0; 8192];
        let n = socket.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        bytes.extend_from_slice(&chunk[..n]);
        let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") else {
            continue;
        };
        let head = String::from_utf8_lossy(&bytes[..end]).into_owned();
        let length: usize = head
            .lines()
            .find_map(|line| {
                line.to_ascii_lowercase()
                    .strip_prefix("content-length:")
                    .map(|value| value.trim().parse().unwrap())
            })
            .unwrap_or(0);
        if bytes.len() >= end + 4 + length {
            let body = (length > 0)
                .then(|| serde_json::from_slice(&bytes[end + 4..end + 4 + length]).unwrap());
            return Some(Seen { head, body });
        }
    }
}

/// A catalog listing `programs` for each `(model, programs)`, and a model
/// with no programs at all.
fn catalog(models: &[(&str, Value)]) -> Value {
    let mut listed: Vec<Value> = models
        .iter()
        .map(|(slug, programs)| {
            json!({"slug": slug, "context_window": 272000,
                "available_access_programs": {"cyber": programs, "daybreak_availability": "available"}})
        })
        .collect();
    listed.push(json!({"slug": "gpt-6-luna", "context_window": 272000}));
    json!({ "models": listed })
}

/// One request of `model` under `daybreak` through `client`.
async fn ask(client: &OpenAIClient, model: &str, daybreak: Option<&Daybreak>) -> Result<(), Error> {
    let model = Model::get(crate::model::Provider::OpenAI, model).expect("a registered model");
    let mut conversation = Conversation::new(model);
    conversation.add_user_message("Hi.");
    let config = GenerationConfig {
        openai_daybreak: daybreak.cloned(),
        ..GenerationConfig::default()
    };
    let mut stream = client.generate_stream(&conversation, &config).await?;
    while let Some(event) = stream.next().await {
        event?;
    }
    Ok(())
}

#[test]
fn the_program_is_chosen_as_codex_chooses_it() {
    use CyberProgram::{DaybreakBlue as Blue, DaybreakRed as Red, Standard};
    use DaybreakChoice::{Omit, Send, Unavailable, Unconfirmed};
    let cases: [(Option<&[CyberProgram]>, bool, DaybreakChoice); 10] = [
        (Some(&[Standard, Blue, Red]), true, Send(Blue)),
        (Some(&[Red, Blue]), true, Send(Blue)),
        (Some(&[Standard, Red]), true, Send(Red)),
        (Some(&[Standard]), true, Unavailable),
        (Some(&[Standard, Blue]), false, Send(Standard)),
        (Some(&[Blue]), false, Omit),
        (Some(&[]), true, Unconfirmed),
        (Some(&[]), false, Unconfirmed),
        (None, true, Unconfirmed),
        (None, false, Unconfirmed),
    ];
    for (programs, enabled, choice) in cases {
        assert_eq!(
            daybreak_choice(programs, enabled),
            choice,
            "{programs:?} {enabled}"
        );
    }
}

#[test]
fn the_catalog_keeps_the_programs_it_knows() {
    let body = json!({"models": [
        {"slug": "gpt-6.2-sol", "available_access_programs": {"cyber": ["standard", "daybreak_blue", "future_program"]}},
        {"slug": "gpt-6-astra", "available_access_programs": {"cyber": []}},
        {"slug": "gpt-6-luna"},
    ]});
    let programs = catalog_programs(&body);
    assert_eq!(
        programs["gpt-6.2-sol"],
        [CyberProgram::Standard, CyberProgram::DaybreakBlue]
    );
    assert!(programs["gpt-6-astra"].is_empty());
    assert!(!programs.contains_key("gpt-6-luna"));
}

/// A model's setting takes precedence until cleared, even on another
/// clone. The request and catalog can use a shorter ID than the setting.
#[tokio::test]
async fn each_request_uses_its_models_setting() {
    let listed = catalog(&[
        ("gpt-6-astra", json!(["standard"])),
        ("gpt-6-sol", json!(["standard", "daybreak_blue"])),
        ("gpt-5.5", json!(["standard", "daybreak_red"])),
    ]);
    let server = Server::start(Answer::Catalog(listed, None), None).await;
    let client = client(&server.url);
    let llm = crate::LLMClient::new().with_openai_client(client.clone());
    let settings = llm.daybreak();
    let worker = settings.clone();
    settings.set_for_model("gpt-6-sol", Some(true));
    assert!(!settings.enabled());
    assert_eq!(
        llm.daybreak_models().await.unwrap(),
        ["gpt-5.5", "gpt-6-sol"]
    );
    ask(&client, "gpt-6-sol", Some(&worker)).await.unwrap();
    ask(&client, "gpt-6-astra", Some(&worker)).await.unwrap();
    settings.set_for_model("gpt-5.5-2026-04-23", Some(true));
    ask(&client, "gpt-5.5-2026-04-23", Some(&worker))
        .await
        .unwrap();
    settings.set_for_model("gpt-6-astra", Some(false));
    settings.set_enabled(true);
    ask(&client, "gpt-6-astra", Some(&worker)).await.unwrap();
    settings.set_for_model("gpt-6-astra", None);
    assert!(matches!(
        ask(&client, "gpt-6-astra", Some(&worker)).await,
        Err(Error::DaybreakUnavailable { .. })
    ));
    assert_eq!(server.catalogs(), 1);
    let programs: Vec<_> = server
        .responses()
        .iter()
        .map(Seen::access_programs)
        .collect();
    assert_eq!(
        programs,
        ["daybreak_blue", "standard", "daybreak_red", "standard"]
            .map(|program| Some(json!({"cyber": program})))
    );
}

#[test]
fn clones_can_change_and_read_their_models_at_once() {
    let settings = Daybreak::default();
    let (done, finished) = std::sync::mpsc::channel();
    for id in ["gpt-6-sol", "gpt-6-luna", "gpt-6-astra", "gpt-5.6-sol"] {
        let (worker, done) = (settings.clone(), done.clone());
        std::thread::spawn(move || {
            for i in 0..1000 {
                let on = i % 2 == 0;
                worker.set_for_model(id, Some(on));
                assert_eq!(worker.enabled_for(id), on);
                assert_eq!(worker.model_settings()[id], on);
            }
            done.send(()).unwrap();
        });
    }
    drop(done);
    for _ in 0..4 {
        finished.recv_timeout(Duration::from_secs(3)).unwrap();
    }
    assert_eq!(settings.model_settings().len(), 4);
}

/// Each case's catalog, the setting and the program the request names. The
/// catalog is read with the login's credentials and Codex's version.
#[tokio::test]
async fn requests_name_the_program_the_catalog_lists() {
    let listed = catalog(&[
        (
            "gpt-6.2-sol",
            json!(["standard", "daybreak_blue", "daybreak_red"]),
        ),
        ("gpt-6-sol", json!(["standard", "daybreak_red"])),
        ("gpt-6-astra", json!(["standard"])),
        ("gpt-5.6-sol", json!([])),
    ]);
    let cases = [
        ("gpt-6.2-sol", true, Some(json!({"cyber": "daybreak_blue"}))),
        ("gpt-6-sol", true, Some(json!({"cyber": "daybreak_red"}))),
        ("gpt-6.2-sol", false, Some(json!({"cyber": "standard"}))),
        ("gpt-6-astra", false, Some(json!({"cyber": "standard"}))),
        // The catalog says nothing of these models' programs.
        ("gpt-5.6-sol", true, None),
        ("gpt-6-luna", true, None),
        ("gpt-6-luna", false, None),
    ];
    for (model, enabled, sent) in cases {
        let server = Server::start(Answer::Catalog(listed.clone(), None), None).await;
        let daybreak = Daybreak::new(enabled);
        ask(&client(&server.url), model, Some(&daybreak))
            .await
            .unwrap();
        let responses = server.responses();
        assert_eq!(responses.len(), 1);
        assert_eq!(responses[0].access_programs(), sent, "{model} {enabled}");
        let catalog = server.seen().into_iter().find(Seen::is_catalog).unwrap();
        assert!(
            catalog
                .head
                .starts_with("GET /models?client_version=0.177.1 "),
            "{}",
            catalog.head
        );
        assert!(catalog.header("authorization").is_some());
        assert_eq!(
            catalog.header("chatgpt-account-id").as_deref(),
            Some("synthetic-account")
        );
    }
}

/// With Daybreak on, a model that lists programs but no Daybreak one is
/// refused before its request is sent.
#[tokio::test]
async fn a_model_without_daybreak_is_refused_before_sending() {
    let listed = catalog(&[("gpt-6-astra", json!(["standard"]))]);
    let server = Server::start(Answer::Catalog(listed, None), None).await;
    let error = ask(
        &client(&server.url),
        "gpt-6-astra",
        Some(&Daybreak::new(true)),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(error, Error::DaybreakUnavailable { .. }),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        "Daybreak isn't available for gpt-6-astra on this ChatGPT login, so the request wasn't sent. Turn Daybreak off, or choose a model that offers it."
    );
    assert!(!error.is_retryable());
    assert!(server.responses().is_empty());
}

/// A model whose programs the catalog doesn't confirm is said once while
/// Daybreak is on, also when the catalog lists no model, and the catalog is
/// fetched once for the requests that follow.
#[tokio::test]
async fn an_unconfirmed_model_is_said_once() {
    for listed in [json!({"models": []}), catalog(&[])] {
        let server = Server::start(Answer::Catalog(listed, None), None).await;
        let daybreak = Daybreak::new(true);
        let mut said = daybreak.unconfirmed();
        let client = client(&server.url);
        for _ in 0..2 {
            ask(&client, "gpt-6-luna", Some(&daybreak)).await.unwrap();
        }
        assert_eq!(said.try_recv().unwrap(), "gpt-6-luna");
        assert!(said.try_recv().is_err());
        assert!(
            server
                .responses()
                .iter()
                .all(|seen| seen.access_programs().is_none())
        );
        assert_eq!(server.catalogs(), 1);
    }
    // With Daybreak off nothing is said.
    let server = Server::start(Answer::Catalog(json!({"models": []}), None), None).await;
    let daybreak = Daybreak::new(false);
    let mut said = daybreak.unconfirmed();
    ask(&client(&server.url), "gpt-6-luna", Some(&daybreak))
        .await
        .unwrap();
    assert!(said.try_recv().is_err());
}

/// A catalog that fails or takes too long leaves the programs unknown, and
/// the request goes out without one, no later than the catalog's timeout.
/// The next request within five minutes doesn't wait for it again.
#[tokio::test]
async fn a_slow_or_failed_catalog_doesnt_hold_the_request_up() {
    let listed = catalog(&[("gpt-6.2-sol", json!(["daybreak_blue"]))]);
    for answer in [
        Answer::Status(500),
        Answer::Status(401),
        Answer::Slow(Duration::from_secs(30), listed),
    ] {
        let server = Server::start(answer.clone(), None).await;
        let daybreak = Daybreak::new(true);
        let mut said = daybreak.unconfirmed();
        let client = client(&server.url);
        let started = Instant::now();
        ask(&client, "gpt-6.2-sol", Some(&daybreak)).await.unwrap();
        assert!(started.elapsed() < CATALOG_TIMEOUT + Duration::from_secs(2));
        assert_eq!(said.try_recv().unwrap(), "gpt-6.2-sol");
        let started = Instant::now();
        ask(&client, "gpt-6.2-sol", Some(&daybreak)).await.unwrap();
        assert!(
            server
                .responses()
                .iter()
                .all(|seen| seen.access_programs().is_none())
        );
        match answer {
            // A refused login is asked again, which answers at once.
            Answer::Status(401) => assert_eq!(server.catalogs(), 2),
            _ => {
                assert!(started.elapsed() < Duration::from_secs(1));
                assert_eq!(server.catalogs(), 1);
            }
        }
    }
}

/// A response that names another catalog version has the catalog fetched
/// again at the next request, and the same version keeps it.
#[tokio::test]
async fn a_new_catalog_version_is_fetched_again() {
    let listed = catalog(&[("gpt-6.2-sol", json!(["daybreak_blue"]))]);
    for (models_etag, fetched) in [("\"v1\"", 1), ("\"v2\"", 2)] {
        let server = Server::start(
            Answer::Catalog(listed.clone(), Some("\"v1\"")),
            Some(models_etag),
        )
        .await;
        let daybreak = Daybreak::new(true);
        let client = client(&server.url);
        for _ in 0..2 {
            ask(&client, "gpt-6.2-sol", Some(&daybreak)).await.unwrap();
        }
        assert_eq!(server.catalogs(), fetched, "{models_etag}");
    }
}

/// An API key, or a request without Daybreak turned on or off, fetches no
/// catalog and names no program.
#[tokio::test]
async fn only_the_chatgpt_login_names_a_program() {
    let listed = catalog(&[("gpt-6.2-sol", json!(["standard", "daybreak_blue"]))]);
    let server = Server::start(Answer::Catalog(listed.clone(), None), None).await;
    let client = client(&server.url);
    ask(&client, "gpt-6.2-sol", None).await.unwrap();
    ask(&client, "gpt-6.2-sol", Some(&Daybreak::default()))
        .await
        .unwrap();
    let server_key = Server::start(Answer::Catalog(listed, None), None).await;
    let key = api_key_client(&server_key.url);
    let model = Model::get(crate::model::Provider::OpenAI, "gpt-6.2-sol").unwrap();
    let mut conversation = Conversation::new(model);
    conversation.add_user_message("Hi.");
    let config = GenerationConfig {
        openai_daybreak: Some(Daybreak::new(true)),
        ..GenerationConfig::default()
    };
    key.generate_text(&conversation, &config).await.ok();
    for server in [server, server_key] {
        assert_eq!(server.catalogs(), 0);
        assert!(
            server
                .responses()
                .iter()
                .all(|seen| seen.access_programs().is_none())
        );
    }
}

/// Requests made at once, on several threads, wait for one fetch of the
/// catalog and all name the program.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn requests_at_once_share_one_fetch() {
    let listed = catalog(&[("gpt-6.2-sol", json!(["daybreak_blue"]))]);
    for _ in 0..5 {
        let server = Server::start(
            Answer::Slow(Duration::from_millis(200), listed.clone()),
            None,
        )
        .await;
        let daybreak = Daybreak::new(true);
        let client = client(&server.url);
        let asked: Vec<_> = (0..8)
            .map(|_| {
                let (client, daybreak) = (client.clone(), daybreak.clone());
                tokio::spawn(async move { ask(&client, "gpt-6.2-sol", Some(&daybreak)).await })
            })
            .collect();
        tokio::time::timeout(Duration::from_secs(10), async {
            for asked in asked {
                asked.await.unwrap().unwrap();
            }
        })
        .await
        .expect("the requests went out");
        assert_eq!(server.catalogs(), 1);
        let responses = server.responses();
        assert_eq!(responses.len(), 8);
        assert!(
            responses
                .iter()
                .all(|seen| seen.access_programs() == Some(json!({"cyber": "daybreak_blue"})))
        );
    }
}

/// A catalog that changed (a response named another version) and then
/// couldn't be fetched again names no Daybreak program from the old one,
/// nor refuses by it, while `standard` still goes out.
#[tokio::test]
async fn an_old_catalog_never_grants_daybreak() {
    let listed = catalog(&[
        ("gpt-6.2-sol", json!(["standard", "daybreak_blue"])),
        ("gpt-6-astra", json!(["standard"])),
    ]);
    for status in [503, 403] {
        for (model, enabled, second) in [
            ("gpt-6.2-sol", true, None),
            ("gpt-6-astra", true, None),
            ("gpt-6.2-sol", false, Some(json!({"cyber": "standard"}))),
        ] {
            let server = Server::start(
                Answer::Then(listed.clone(), "\"v1\"", status),
                Some("\"v2\""),
            )
            .await;
            let daybreak = Daybreak::new(enabled);
            let client = client(&server.url);
            // The first request goes by the catalog, and its response names
            // another version.
            ask(&client, "gpt-6.2-sol", Some(&daybreak)).await.unwrap();
            ask(&client, model, Some(&daybreak)).await.unwrap();
            assert_eq!(server.catalogs(), 2);
            let llm = crate::LLMClient::new()
                .with_openai_client(client)
                .with_daybreak(daybreak);
            assert_eq!(llm.daybreak_models().await, None);
            let responses = server.responses();
            let last = responses.last().unwrap();
            let expected = if status == 403 { None } else { second.clone() };
            assert_eq!(
                last.access_programs(),
                expected,
                "{status} {model} {enabled}"
            );
        }
    }
}

/// One login's slow catalog doesn't hold up a request of another login
/// on the same Daybreak setting.
#[tokio::test]
async fn one_logins_slow_catalog_doesnt_hold_up_another() {
    let listed = catalog(&[("gpt-6.2-sol", json!(["daybreak_blue"]))]);
    let slow = Server::start(Answer::Slow(Duration::from_secs(30), listed.clone()), None).await;
    let fast = Server::start(Answer::Catalog(listed, None), None).await;
    let daybreak = Daybreak::new(true);
    let first = client(&slow.url);
    let mut second = client(&fast.url);
    let OpenAIAuth::ChatGptOAuth(mut credentials) = second.snapshot_auth().await else {
        unreachable!()
    };
    credentials.account_id = "another-account".into();
    second.auth = Arc::new(tokio::sync::RwLock::new(OpenAIAuth::ChatGptOAuth(
        credentials,
    )));
    let waiting = {
        let daybreak = daybreak.clone();
        tokio::spawn(async move { ask(&first, "gpt-6.2-sol", Some(&daybreak)).await })
    };
    tokio::time::sleep(Duration::from_millis(200)).await;
    let started = Instant::now();
    ask(&second, "gpt-6.2-sol", Some(&daybreak)).await.unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(
        fast.responses()[0].access_programs(),
        Some(json!({"cyber": "daybreak_blue"}))
    );
    waiting.abort();
}

/// A session's client fetches its login's catalog as it starts, so the
/// first request finds it.
#[tokio::test]
async fn the_catalog_is_fetched_ahead() {
    let listed = catalog(&[("gpt-6.2-sol", json!(["daybreak_blue"]))]);
    let server = Server::start(Answer::Catalog(listed, None), None).await;
    let llm = crate::LLMClient::new().with_openai_client(client(&server.url));
    llm.prefetch_daybreak_catalogs();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(server.catalogs(), 0, "nothing until Daybreak is set");
    llm.daybreak().set_enabled(true);
    llm.prefetch_daybreak_catalogs();
    tokio::time::timeout(Duration::from_secs(5), async {
        while server.catalogs() == 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let model = Model::get(crate::model::Provider::OpenAI, "gpt-6.2-sol").unwrap();
    let mut conversation = Conversation::new(model);
    conversation.add_user_message("Hi.");
    let mut stream = llm
        .generate_stream(&conversation, GenerationConfig::default())
        .await
        .unwrap();
    while stream.next().await.is_some() {}
    assert_eq!(server.catalogs(), 1);
    assert_eq!(
        server.responses()[0].access_programs(),
        Some(json!({"cyber": "daybreak_blue"}))
    );
}
