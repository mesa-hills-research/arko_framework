//! An OpenAI credential goes only to its own endpoint. A model that names a
//! route ([`Model::openai_route`]) is sent that way only, and a request
//! whose credentials are of the other route fails with nothing sent. Each
//! test runs one server per endpoint and checks the head of every request
//! either one received.

use crate::providers::ProviderClient;
use crate::providers::openai::{ChatGptAccount, ChatGptAccounts, OpenAIClient};
use crate::{
    ChatGptOAuthCredentials, Conversation, Daybreak, GenerationConfig, Model, OpenAIAuth,
    OpenAIRoute,
};
use std::sync::{Arc, Mutex};

/// What a server saw of a request: its request line and credentials.
#[derive(Debug, Clone)]
pub(crate) struct Head {
    pub line: String,
    pub authorization: Option<String>,
    pub account: Option<String>,
}

/// A local server that keeps each request's head and answers 500, so a
/// request fails as soon as it arrives.
pub(crate) struct Server {
    pub url: String,
    seen: Arc<Mutex<Vec<Head>>>,
}

impl Server {
    pub(crate) async fn start() -> Self {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let kept = seen.clone();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let kept = kept.clone();
                tokio::spawn(async move {
                    let mut request = Vec::new();
                    let mut chunk = [0; 8192];
                    while let Ok(n @ 1..) = socket.read(&mut chunk).await {
                        request.extend_from_slice(&chunk[..n]);
                        let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n") else {
                            continue;
                        };
                        let head = String::from_utf8_lossy(&request[..end]).to_string();
                        let header = |name: &str| {
                            head.lines().skip(1).find_map(|line| {
                                let (key, value) = line.split_once(':')?;
                                key.trim()
                                    .eq_ignore_ascii_case(name)
                                    .then(|| value.trim().to_string())
                            })
                        };
                        let length: usize = header("content-length")
                            .and_then(|value| value.parse().ok())
                            .unwrap_or(0);
                        if request.len() >= end + 4 + length {
                            kept.lock().unwrap().push(Head {
                                line: head.lines().next().unwrap_or_default().to_string(),
                                authorization: header("authorization"),
                                account: header("chatgpt-account-id"),
                            });
                            break;
                        }
                    }
                    let _ = socket
                        .write_all(b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
                        .await;
                });
            }
        });
        Self { url, seen }
    }

    pub(crate) fn seen(&self) -> Vec<Head> {
        self.seen.lock().unwrap().clone()
    }
}

/// A ChatGPT access token that expires in 2100.
pub(crate) fn token() -> String {
    use base64::Engine;
    let part = |json: &str| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(json);
    format!(
        "{}.{}.signature",
        part(r#"{"alg":"none"}"#),
        part(r#"{"exp":4102444800}"#)
    )
}

/// The OpenAI API's server and the ChatGPT backend's.
pub(crate) struct Endpoints {
    pub api: Server,
    pub chatgpt: Server,
}

impl Endpoints {
    pub(crate) async fn start() -> Self {
        Self {
            api: Server::start().await,
            chatgpt: Server::start().await,
        }
    }

    /// A client with an API key, on the API's server.
    pub(crate) fn key(&self, key: &str) -> OpenAIClient {
        OpenAIClient::new(key).with_base_url(&self.api.url)
    }

    /// A client with a ChatGPT login of `account`, on the backend's server.
    pub(crate) fn login(&self, account: &str) -> OpenAIClient {
        OpenAIClient::new_chatgpt_oauth(&token(), None, account).with_base_url(&self.chatgpt.url)
    }

    /// An account list of `accounts`, in order, on the backend's server.
    pub(crate) fn accounts(&self, accounts: &[&str]) -> ChatGptAccounts {
        ChatGptAccounts::new(
            accounts
                .iter()
                .map(|account| ChatGptAccount::new(*account, self.login(account))),
        )
        .unwrap()
        .with_usage_url(format!("{}/usage", self.chatgpt.url))
    }

    /// How many requests each server got, the API's first.
    pub(crate) fn counts(&self) -> (usize, usize) {
        (self.api.seen().len(), self.chatgpt.seen().len())
    }

    /// Every request the API got carried an API key and nothing of a login,
    /// and every request the backend got carried the login and no key.
    pub(crate) fn assert_own_credentials(&self) {
        let login = format!("Bearer {}", token());
        for head in self.api.seen() {
            let authorization = head.authorization.clone().unwrap_or_default();
            assert!(authorization.starts_with("Bearer sk-"), "{head:?}");
            assert_eq!(head.account, None, "{head:?}");
        }
        for head in self.chatgpt.seen() {
            assert_eq!(
                head.authorization.as_deref(),
                Some(login.as_str()),
                "{head:?}"
            );
            assert!(
                head.account
                    .as_deref()
                    .is_some_and(|account| account.starts_with("acct-")),
                "{head:?}"
            );
        }
    }
}

/// A conversation of GPT-6.2 Sol sent by `route`, or the client's default.
pub(crate) fn sol(route: Option<OpenAIRoute>) -> Conversation {
    let model = Model::openai_gpt_6_2_sol();
    let mut conversation = Conversation::new(match route {
        Some(route) => model.with_openai_route(route),
        None => model,
    });
    conversation.add_user_message("Hi.");
    conversation
}

/// The error of a request sent through `client`'s `generate_text`, or of
/// opening its stream when `stream`.
async fn refusal(
    client: &(impl ProviderClient + ?Sized),
    conversation: &Conversation,
    config: &GenerationConfig,
    stream: bool,
) -> String {
    let error = match stream {
        false => client.generate_text(conversation, config).await.err(),
        true => client.generate_stream(conversation, config).await.err(),
    };
    error.expect("refused").to_string()
}

/// Sends `conversation` through `client` and waits for it to fail at the
/// server.
async fn send(client: &(impl ProviderClient + ?Sized), conversation: &Conversation) {
    let sent = client
        .generate_text(conversation, &GenerationConfig::default())
        .await;
    assert!(sent.is_err(), "the servers answer 500");
}

/// A client sends the models of its own route and those that name none,
/// and refuses the other route's with nothing sent, uploads and the
/// Daybreak catalog included.
#[tokio::test]
async fn a_client_sends_only_the_models_of_its_route() {
    use OpenAIRoute::{ApiKey, ChatGpt};
    let endpoints = Endpoints::start().await;
    let daybreak = GenerationConfig::default().with_openai_daybreak(Daybreak::new(true));

    let key = endpoints.key("sk-own");
    for stream in [false, true] {
        let refused = refusal(&key, &sol(Some(ChatGpt)), &daybreak, stream).await;
        assert_eq!(
            refused,
            "Invalid request: gpt-6.2-sol is sent with a ChatGPT login, and this OpenAI client signs in with an API key. Nothing was sent."
        );
    }
    let login = endpoints.login("acct-own");
    for stream in [false, true] {
        let refused = refusal(&login, &sol(Some(ApiKey)), &daybreak, stream).await;
        assert!(refused.contains("Nothing was sent"), "{refused}");
    }
    assert_eq!(endpoints.counts(), (0, 0));

    send(&key, &sol(None)).await;
    send(&key, &sol(Some(ApiKey))).await;
    assert_eq!(endpoints.counts(), (2, 0));
    send(&login, &sol(None)).await;
    send(&login, &sol(Some(ChatGpt))).await;
    assert_eq!(endpoints.counts(), (2, 2));
    endpoints.assert_own_credentials();
    for head in endpoints.api.seen().iter().chain(&endpoints.chatgpt.seen()) {
        assert_eq!(head.line, "POST /responses HTTP/1.1");
    }
}

/// Credentials replaced with the other kind after the fact change the
/// client's route, and a model of its old route is refused.
#[tokio::test]
async fn credentials_replaced_by_the_other_kind_send_nothing_for_the_old_route() {
    use OpenAIRoute::{ApiKey, ChatGpt};
    let endpoints = Endpoints::start().await;
    let key = endpoints.key("sk-own");
    let clone = key.clone();
    assert_eq!(key.route(), ApiKey);
    clone
        .update_auth(OpenAIAuth::ChatGptOAuth(ChatGptOAuthCredentials {
            access_token: token(),
            refresh_token: None,
            account_id: "acct-swapped".into(),
        }))
        .await;
    assert_eq!(key.route(), ChatGpt);
    assert!(key.is_chatgpt_oauth().await);
    for stream in [false, true] {
        let refused = refusal(&key, &sol(Some(ApiKey)), &Default::default(), stream).await;
        assert!(refused.contains("Nothing was sent"), "{refused}");
    }
    assert_eq!(endpoints.counts(), (0, 0));

    clone
        .update_auth(OpenAIAuth::ApiKey("sk-again".into()))
        .await;
    assert_eq!(key.route(), ApiKey);
    send(&key, &sol(Some(ApiKey))).await;
    assert_eq!(endpoints.counts(), (1, 0));
    assert_eq!(
        endpoints.api.seen()[0].authorization.as_deref(),
        Some("Bearer sk-again")
    );
    endpoints.assert_own_credentials();
}

/// An account list signs in with its logins only. A model sent with an API
/// key is refused before any usage check or refresh, and an account whose
/// client was given an API key afterwards sends nothing, also for a model
/// that names no route.
#[tokio::test]
async fn an_account_list_sends_only_with_its_logins() {
    let endpoints = Endpoints::start().await;
    let accounts = endpoints.accounts(&["acct-one"]);
    for stream in [false, true] {
        let refused = refusal(
            &accounts,
            &sol(Some(OpenAIRoute::ApiKey)),
            &Default::default(),
            stream,
        )
        .await;
        assert_eq!(
            refused,
            "Invalid request: gpt-6.2-sol is sent with an API key, and a ChatGPT account list signs in with ChatGPT logins. Nothing was sent."
        );
    }
    assert_eq!(endpoints.counts(), (0, 0));

    send(&accounts, &sol(None)).await;
    send(&accounts, &sol(Some(OpenAIRoute::ChatGpt))).await;
    assert_eq!(endpoints.counts(), (0, 2));
    endpoints.assert_own_credentials();

    accounts.accounts()[0]
        .client()
        .update_auth(OpenAIAuth::ApiKey("sk-swapped".into()))
        .await;
    for stream in [false, true] {
        let refused = refusal(&accounts, &sol(None), &Default::default(), stream).await;
        assert!(refused.contains("Nothing was sent"), "{refused}");
    }
    assert_eq!(endpoints.counts(), (0, 2));
}

/// GPT-6.1 Terra as arko_ai 0.6.0 saved it in an agent's configuration.
pub(crate) const SAVED_BY_0_6_0: &str = r#"{"provider": "OpenAI", "id": "gpt-6.1-terra", "model_type": "Reasoning", "max_input_tokens": 922000, "max_output_tokens": 128000, "supports_image_input": true, "supports_cache": true, "pricing": {"input_cost_per_million": 1.0, "output_cost_per_million": 5.0, "cached_input_cost_per_million": 0.05, "cache_write_cost_per_million": 1.25, "large_input_threshold": 272000, "large_input_cost_per_million": 2.0, "large_output_cost_per_million": 7.5, "large_cached_input_cost_per_million": 0.1, "large_cache_write_cost_per_million": 2.5, "reasoning_output_cost_per_million": null, "cache_write_1h_cost_per_million": 2.5, "large_cache_write_1h_cost_per_million": 5.0, "service_tiers": [{"tier": "fast", "multiplier": 2.0, "applies_to_long_context": true}, {"tier": "flex", "multiplier": 0.5, "applies_to_long_context": true}]}}"#;

/// A model saved before routes existed loads with none and is saved as it
/// was, and a routed model keeps its route, also when a restored
/// conversation takes the registry's current entry for it.
#[test]
fn a_saved_model_keeps_its_shape_and_its_route() {
    let saved: serde_json::Value = serde_json::from_str(SAVED_BY_0_6_0).unwrap();
    let loaded: Model = serde_json::from_value(saved.clone()).unwrap();
    assert_eq!(loaded.openai_route, None);
    assert_eq!(serde_json::to_value(&loaded).unwrap(), saved);

    for (route, name) in [
        (OpenAIRoute::ApiKey, "api-key"),
        (OpenAIRoute::ChatGpt, "chatgpt"),
    ] {
        let routed = loaded.clone().with_openai_route(route);
        let value = serde_json::to_value(&routed).unwrap();
        assert_eq!(value["openai_route"], name);
        let back: Model = serde_json::from_value(value).unwrap();
        assert_eq!(back.openai_route, Some(route));

        // A conversation's model is replaced by the registry's entry on load,
        // with the saved route.
        let mut conversation = Conversation::new(routed);
        conversation.model.pricing.input_cost_per_million = 99.0;
        let json = serde_json::to_string(&conversation).unwrap();
        let restored: Conversation = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.model.openai_route, Some(route));
        let current = Model::get(crate::Provider::OpenAI, "gpt-6.1-terra").unwrap();
        assert_eq!(
            restored.model.pricing.input_cost_per_million,
            current.pricing.input_cost_per_million
        );
    }
    let conversation = Conversation::new(loaded);
    let json = serde_json::to_string(&conversation).unwrap();
    let restored: Conversation = serde_json::from_str(&json).unwrap();
    assert_eq!(restored.model.openai_route, None);
}
