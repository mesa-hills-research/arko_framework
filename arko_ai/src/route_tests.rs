//! An OpenAI credential goes only to its own endpoint. A model that names a
//! route ([`Model::openai_route`]) is sent that way only, and a request
//! whose credentials are of the other route fails with nothing sent. Each
//! test runs one server per endpoint and checks the head of every request
//! either one received.

use crate::providers::ProviderClient;
use crate::providers::openai::{ChatGptAccount, ChatGptAccounts, OpenAIClient};
use crate::{
    ChatGptOAuthCredentials, Conversation, Daybreak, GenerationConfig, LLMClient, Model,
    OpenAIAuth, OpenAIRoute,
};
use std::sync::{Arc, Mutex};

/// What a server saw of a request: its request line and credentials.
#[derive(Debug, Clone)]
pub(crate) struct Head {
    pub line: String,
    pub authorization: Option<String>,
    pub account: Option<String>,
    pub user_agent: Option<String>,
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
                                user_agent: header("user-agent"),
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

/// Sends `conversation` through `client` and returns its error.
pub(crate) async fn through(client: &LLMClient, conversation: &Conversation) -> String {
    match client
        .generate_text(conversation, GenerationConfig::default())
        .await
    {
        Ok(_) => "ok".to_string(),
        Err(error) => error.to_string(),
    }
}

/// One client holds both routes and sends each model by its own, a model
/// that names none by the default, and requests on both at once.
#[tokio::test]
async fn one_client_sends_each_model_by_its_route() {
    use OpenAIRoute::{ApiKey, ChatGpt};
    let endpoints = Endpoints::start().await;
    let client = LLMClient::new()
        .with_openai_client(endpoints.key("sk-own"))
        .with_chatgpt_accounts(endpoints.accounts(&["acct-one"]));
    assert!(client.has_openai_route(ApiKey) && client.has_openai_route(ChatGpt));
    // The route configured last is the default.
    assert_eq!(client.openai_default_route(), Some(ChatGpt));
    assert!(client.chatgpt_accounts().is_some());

    through(&client, &sol(None)).await;
    assert_eq!(endpoints.counts(), (0, 1));
    through(&client, &sol(Some(ApiKey))).await;
    assert_eq!(endpoints.counts(), (1, 1));
    through(&client, &sol(Some(ChatGpt))).await;
    assert_eq!(endpoints.counts(), (1, 2));
    endpoints.assert_own_credentials();

    // What depends on the route is each model's own.
    let (plain, by_key, by_login) = (
        Model::openai_gpt_6_2_sol(),
        Model::openai_gpt_6_2_sol().with_openai_route(ApiKey),
        Model::openai_gpt_6_2_sol().with_openai_route(ChatGpt),
    );
    assert!(client.uses_chatgpt_oauth(&plain));
    assert!(!client.uses_chatgpt_oauth(&by_key));
    assert!(client.uses_chatgpt_oauth(&by_login));
    assert_eq!(
        client.max_input_tokens(&by_key).await,
        Some(plain.max_input_tokens)
    );
    assert_eq!(
        client.max_input_tokens(&by_login).await,
        Some(crate::input_limit::chatgpt_oauth_max_input_tokens(
            &plain.id
        ))
    );
    assert_ne!(
        plain.max_input_tokens,
        crate::input_limit::chatgpt_oauth_max_input_tokens(&plain.id)
    );
    let off = GenerationConfig::default().with_prompt_caching(false);
    assert_eq!(
        client.prompt_cache_lifetime(&by_key, &off).await,
        crate::PromptCacheLifetime::Disabled
    );
    assert_eq!(
        client.prompt_cache_lifetime(&by_login, &off).await,
        crate::PromptCacheLifetime::Known(crate::prompt_cache::CHATGPT_OAUTH_PROMPT_CACHE_LIFETIME)
    );

    // The default route is the client's to set, and a clone's builder
    // leaves the others alone.
    let key_first = client.clone().with_openai_default_route(ApiKey);
    through(&key_first, &sol(None)).await;
    assert_eq!(endpoints.counts(), (2, 2));
    through(&client, &sol(None)).await;
    assert_eq!(endpoints.counts(), (2, 3));
    client.set_openai_default_route(ApiKey);
    through(&client, &sol(None)).await;
    assert_eq!(endpoints.counts(), (3, 3));
    endpoints.assert_own_credentials();
}

/// Requests on both routes at once, from several threads, each go with
/// their own route's credentials.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_requests_on_both_routes_keep_their_credentials() {
    use OpenAIRoute::{ApiKey, ChatGpt};
    let endpoints = Endpoints::start().await;
    let client = LLMClient::new()
        .with_chatgpt_accounts(endpoints.accounts(&["acct-one", "acct-two"]))
        .with_openai_client(endpoints.key("sk-own"));
    assert_eq!(client.openai_default_route(), Some(ApiKey));
    let tasks: Vec<_> = (0..40)
        .map(|n| {
            let client = client.clone();
            let route = [None, Some(ApiKey), Some(ChatGpt), Some(ChatGpt)][n % 4];
            tokio::spawn(async move { through(&client, &sol(route)).await })
        })
        .collect();
    let finished = tokio::time::timeout(
        std::time::Duration::from_secs(30),
        futures::future::join_all(tasks),
    )
    .await
    .expect("every request finished");
    assert!(finished.iter().all(|task| task.is_ok()));
    assert_eq!(endpoints.counts(), (20, 20));
    endpoints.assert_own_credentials();
}

/// A route without credentials fails, and nothing moves to the other
/// route, for a model that names it or one whose default it is.
#[tokio::test]
async fn a_route_without_credentials_sends_nothing_the_other_way() {
    use OpenAIRoute::{ApiKey, ChatGpt};
    let endpoints = Endpoints::start().await;
    let key_only = LLMClient::new().with_openai_client(endpoints.key("sk-own"));
    assert_eq!(
        through(&key_only, &sol(Some(ChatGpt))).await,
        "Missing API key for provider: OpenAI. gpt-6.2-sol is sent with a ChatGPT login, and this client has none"
    );
    let login_default = key_only.clone().with_openai_default_route(ChatGpt);
    let refused = through(&login_default, &sol(None)).await;
    assert!(refused.contains("sent with a ChatGPT login"), "{refused}");
    // The route is the login's, though it can't be used.
    assert!(login_default.uses_chatgpt_oauth(&Model::openai_gpt_6_2_sol()));
    assert!(!login_default.has_openai_route(ChatGpt));

    let login_only = LLMClient::new().with_chatgpt_accounts(endpoints.accounts(&["acct-one"]));
    let refused = through(&login_only, &sol(Some(ApiKey))).await;
    assert!(refused.contains("sent with an API key"), "{refused}");
    let nothing = LLMClient::new();
    assert_eq!(nothing.openai_default_route(), None);
    assert!(!nothing.has_provider(&crate::Provider::OpenAI));
    assert_eq!(
        through(&nothing, &sol(None)).await,
        "Missing API key for provider: OpenAI"
    );
    assert_eq!(endpoints.counts(), (0, 0));
}

/// A key added while the client is in use serves its own route, and the
/// login keeps the models on it. `set_openai_client` still moves the models
/// that name no route.
#[tokio::test]
async fn a_key_added_in_use_leaves_the_login_in_place() {
    use OpenAIRoute::{ApiKey, ChatGpt};
    let endpoints = Endpoints::start().await;
    let client = LLMClient::new().with_chatgpt_accounts(endpoints.accounts(&["acct-one"]));
    let before = client.clone();
    assert!(!client.has_openai_route(ApiKey));

    client.set_openai_route_client(endpoints.key("sk-added"));
    let after = client.clone();
    for clone in [&before, &after] {
        assert!(clone.has_openai_route(ApiKey));
        assert_eq!(clone.openai_default_route(), Some(ChatGpt));
    }
    through(&before, &sol(None)).await;
    assert_eq!(endpoints.counts(), (0, 1));
    through(&after, &sol(Some(ApiKey))).await;
    assert_eq!(endpoints.counts(), (1, 1));
    assert_eq!(
        endpoints.api.seen()[0].authorization.as_deref(),
        Some("Bearer sk-added")
    );

    client.set_openai_client(endpoints.key("sk-set"));
    assert_eq!(before.openai_default_route(), Some(ApiKey));
    through(&before, &sol(None)).await;
    assert_eq!(endpoints.counts(), (2, 1));
    assert_eq!(
        endpoints.api.seen()[1].authorization.as_deref(),
        Some("Bearer sk-set")
    );
    through(&before, &sol(Some(ChatGpt))).await;
    assert_eq!(endpoints.counts(), (2, 2));
    assert!(before.chatgpt_accounts().is_some());
    assert!(before.openai_chatgpt_oauth_credentials().await.is_some());
    endpoints.assert_own_credentials();
}

/// An account list set while the client is in use adds the ChatGPT route
/// for every clone and leaves the default. A second list updates the first
/// in place.
#[tokio::test]
async fn chatgpt_accounts_set_in_use_add_the_login() {
    use OpenAIRoute::{ApiKey, ChatGpt};
    let endpoints = Endpoints::start().await;
    let client = LLMClient::new().with_openai_client(endpoints.key("sk-own"));
    let before = client.clone();
    assert!(client.chatgpt_accounts().is_none());

    client
        .set_chatgpt_accounts(endpoints.accounts(&["acct-one"]))
        .unwrap();
    let after = client.clone();
    for clone in [&before, &after] {
        assert!(clone.has_openai_route(ChatGpt));
        assert_eq!(clone.openai_default_route(), Some(ApiKey));
        let labels: Vec<_> = clone
            .chatgpt_accounts()
            .unwrap()
            .accounts()
            .iter()
            .map(|account| account.label().to_string())
            .collect();
        assert_eq!(labels, ["acct-one"]);
    }
    through(&before, &sol(None)).await;
    through(&after, &sol(Some(ChatGpt))).await;
    assert_eq!(endpoints.counts(), (1, 1));
    assert_eq!(
        endpoints.chatgpt.seen()[0].account.as_deref(),
        Some("acct-one")
    );

    // A second list: the first keeps its place and takes its entries.
    let first = client.chatgpt_accounts().unwrap() as *const ChatGptAccounts;
    before
        .set_chatgpt_accounts(endpoints.accounts(&["acct-two"]))
        .unwrap();
    assert_eq!(after.chatgpt_accounts().unwrap() as *const _, first);
    through(&after, &sol(Some(ChatGpt))).await;
    assert_eq!(endpoints.counts(), (1, 2));
    assert_eq!(
        endpoints.chatgpt.seen()[1].account.as_deref(),
        Some("acct-two")
    );

    // A list set in use comes before a login a clone was built with, and a
    // login client set afterwards before the list.
    let built = after
        .clone()
        .with_openai_client(endpoints.login("acct-built"));
    through(&built, &sol(None)).await;
    assert_eq!(
        endpoints.chatgpt.seen()[2].account.as_deref(),
        Some("acct-two")
    );
    client.set_openai_route_client(endpoints.login("acct-set"));
    through(&built, &sol(None)).await;
    assert_eq!(
        endpoints.chatgpt.seen()[3].account.as_deref(),
        Some("acct-set")
    );
    client
        .set_chatgpt_accounts(endpoints.accounts(&["acct-two"]))
        .unwrap();
    through(&built, &sol(None)).await;
    assert_eq!(
        endpoints.chatgpt.seen()[4].account.as_deref(),
        Some("acct-two")
    );
    assert_eq!(endpoints.counts(), (1, 5));
    endpoints.assert_own_credentials();
}

/// `update_openai_auth` replaces the credentials of their own route only,
/// and a client of one route given the other kind of credentials after it
/// was put in place sends nothing.
#[tokio::test]
async fn swapped_credentials_reach_only_their_own_route() {
    use OpenAIRoute::{ApiKey, ChatGpt};
    let endpoints = Endpoints::start().await;
    let key = endpoints.key("sk-own");
    let client = LLMClient::new()
        .with_openai_client(key.clone())
        .with_openai_client(endpoints.login("acct-one"));

    client
        .update_openai_auth(OpenAIAuth::ApiKey("sk-new".into()))
        .await
        .unwrap();
    through(&client, &sol(Some(ApiKey))).await;
    through(&client, &sol(None)).await;
    assert_eq!(endpoints.counts(), (1, 1));
    assert_eq!(
        endpoints.api.seen()[0].authorization.as_deref(),
        Some("Bearer sk-new")
    );

    // A route without a client is no place for credentials.
    let key_only = LLMClient::new().with_openai_client(endpoints.key("sk-own"));
    let refused = key_only
        .update_openai_auth(OpenAIAuth::ChatGptOAuth(ChatGptOAuthCredentials {
            access_token: token(),
            refresh_token: None,
            account_id: "acct-one".into(),
        }))
        .await
        .unwrap_err();
    assert!(
        refused
            .to_string()
            .contains("signs in with a ChatGPT login"),
        "{refused}"
    );
    assert!(!key_only.has_openai_route(ChatGpt));

    // The API key route's client, given a login behind the client's back,
    // sends nothing for models that name the key or take it by default.
    key.update_auth(OpenAIAuth::ChatGptOAuth(ChatGptOAuthCredentials {
        access_token: token(),
        refresh_token: None,
        account_id: "acct-swapped".into(),
    }))
    .await;
    let key_default = client.clone().with_openai_default_route(ApiKey);
    for (sent_by, conversation) in [(&client, sol(Some(ApiKey))), (&key_default, sol(None))] {
        let refused = through(sent_by, &conversation).await;
        assert!(refused.contains("Nothing was sent"), "{refused}");
    }
    assert_eq!(endpoints.counts(), (1, 1));
    through(&client, &sol(Some(ChatGpt))).await;
    assert_eq!(endpoints.counts(), (1, 2));
    endpoints.assert_own_credentials();
}

/// The OAuth methods act on the ChatGPT login whatever the default route
/// is, and a model refreshes the login only when it goes by it.
#[tokio::test]
async fn the_oauth_methods_act_on_the_login() {
    use OpenAIRoute::{ApiKey, ChatGpt};
    let endpoints = Endpoints::start().await;
    let client = LLMClient::new()
        .with_openai_client(endpoints.login("acct-one"))
        .with_openai_client(endpoints.key("sk-own"));
    assert_eq!(client.openai_default_route(), Some(ApiKey));
    let credentials = client.openai_chatgpt_oauth_credentials().await.unwrap();
    assert_eq!(credentials.account_id, "acct-one");
    let margin = std::time::Duration::from_secs(60);
    assert!(!client.is_openai_token_expired(margin).await);
    for model in [
        Model::openai_gpt_6_2_sol(),
        Model::openai_gpt_6_2_sol().with_openai_route(ChatGpt),
    ] {
        // The token expires in 2100, so nothing is refreshed either way.
        assert!(
            client
                .refresh_openai_oauth_token_if_expiring_for(&model, margin)
                .await
                .unwrap()
                .is_none()
        );
    }
    // A model that goes by the key leaves an expiring login alone.
    let expiring = LLMClient::new()
        .with_openai_chatgpt_oauth("not-a-jwt", Some("refresh"), "acct-one")
        .with_openai_client(endpoints.key("sk-own"));
    assert!(expiring.is_openai_token_expired(margin).await);
    assert!(
        expiring
            .refresh_openai_oauth_token_if_expiring_for(&Model::openai_gpt_6_2_sol(), margin)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(endpoints.counts(), (0, 0));

    // Without a login, a refresh fails as it did on a client of one route.
    let key_only = LLMClient::new().with_openai_client(endpoints.key("sk-own"));
    for refreshed in [
        key_only.refresh_openai_oauth_token().await,
        key_only.refresh_openai_oauth_token_once().await,
    ] {
        assert!(matches!(refreshed, Err(crate::Error::InvalidRequest(_))));
    }
    assert!(matches!(
        LLMClient::new().refresh_openai_oauth_token().await,
        Err(crate::Error::MissingApiKey(_))
    ));
}

/// A client a setter replaces is dropped after the lock, so code it runs
/// as it goes (a request hook's `Drop`) can use the `LLMClient`.
#[test]
fn a_replaced_client_is_dropped_outside_the_lock() {
    struct Reenters(LLMClient);
    impl crate::OpenAIRequestHook for Reenters {}
    impl Drop for Reenters {
        fn drop(&mut self) {
            let _ = self.0.has_provider(&crate::Provider::OpenAI);
        }
    }
    let client = LLMClient::new();
    let (done, finished) = std::sync::mpsc::channel();
    let setter = client.clone();
    std::thread::spawn(move || {
        // Each hook holds a clone of the client it is set on.
        let hooked = |key: &str| {
            OpenAIClient::new(key).with_request_hook(Some(Arc::new(Reenters(setter.clone()))))
        };
        setter.set_openai_client(hooked("sk-a"));
        setter.set_openai_client(hooked("sk-b"));
        setter.set_openai_route_client(hooked("sk-c"));
        setter.set_openai_route_client(OpenAIClient::new("sk-d"));
        done.send(()).unwrap();
    });
    finished
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the setters returned");
    assert!(client.has_openai_route(OpenAIRoute::ApiKey));
}

/// Routes set while the client is in use leave the default to the first of
/// them, the one a builder set, or the one a setter named.
#[tokio::test]
async fn routes_set_in_use_keep_the_first_as_the_default() {
    use OpenAIRoute::{ApiKey, ChatGpt};
    let endpoints = Endpoints::start().await;
    let client = LLMClient::new();
    assert_eq!(client.openai_default_route(), None);
    client.set_openai_route_client(endpoints.key("sk-own"));
    assert_eq!(client.openai_default_route(), Some(ApiKey));
    client
        .set_chatgpt_accounts(endpoints.accounts(&["acct-one"]))
        .unwrap();
    assert_eq!(client.openai_default_route(), Some(ApiKey));
    client.set_openai_route_client(endpoints.login("acct-two"));
    assert_eq!(client.openai_default_route(), Some(ApiKey));
    // A builder's default comes before, and a setter's before that.
    let built = client.clone().with_openai_default_route(ChatGpt);
    assert_eq!(built.openai_default_route(), Some(ChatGpt));
    client.set_openai_client(endpoints.key("sk-set"));
    assert_eq!(built.openai_default_route(), Some(ApiKey));
    client.set_openai_default_route(ChatGpt);
    assert_eq!(built.openai_default_route(), Some(ChatGpt));

    // A login given an API key behind the client's back is no ChatGPT route.
    let login = endpoints.login("acct-one");
    let swapped = LLMClient::new().with_openai_client(login.clone());
    assert!(swapped.has_openai_route(ChatGpt));
    login
        .update_auth(OpenAIAuth::ApiKey("sk-swapped".into()))
        .await;
    assert!(!swapped.has_openai_route(ChatGpt));
    assert!(swapped.uses_chatgpt_oauth(&Model::openai_gpt_6_2_sol()));
    assert_eq!(endpoints.counts(), (0, 0));
}

/// Each clone's requests through an account list set in use take that
/// clone's OpenAI settings, made before or after the list was set, as with
/// a client set in use.
#[tokio::test]
async fn an_account_list_set_in_use_takes_each_clones_settings() {
    let endpoints = Endpoints::start().await;
    let base = LLMClient::new();
    let earlier = base.clone().with_openai_user_agent("earlier/0");
    let client = base.with_openai_user_agent("first/1");
    client
        .set_chatgpt_accounts(endpoints.accounts(&["acct-one"]))
        .unwrap();
    client.set_openai_route_client(endpoints.key("sk-own"));
    let later = client.clone().with_openai_user_agent("later/2");
    for (sent_by, route) in [
        (&client, None),
        (&earlier, None),
        (&later, None),
        (&client, None),
        (&earlier, Some(OpenAIRoute::ApiKey)),
        (&later, Some(OpenAIRoute::ApiKey)),
    ] {
        through(sent_by, &sol(route)).await;
    }
    let agents = |server: &Server| -> Vec<Option<String>> {
        server
            .seen()
            .into_iter()
            .map(|head| head.user_agent)
            .collect()
    };
    let named = |names: &[&str]| -> Vec<Option<String>> {
        names.iter().map(|name| Some(name.to_string())).collect()
    };
    assert_eq!(
        agents(&endpoints.chatgpt),
        named(&["first/1", "earlier/0", "later/2", "first/1"])
    );
    assert_eq!(agents(&endpoints.api), named(&["earlier/0", "later/2"]));
    endpoints.assert_own_credentials();
}

/// The Daybreak catalog is fetched for the logins the ChatGPT route sends
/// with, not for one an account list set in use stands in front of.
#[tokio::test]
async fn daybreak_catalogs_are_fetched_for_the_logins_in_use() {
    let old = Endpoints::start().await;
    let new = Endpoints::start().await;
    let client = LLMClient::new().with_openai_client(old.login("acct-old"));
    client
        .set_chatgpt_accounts(new.accounts(&["acct-new"]))
        .unwrap();
    client.daybreak().set_enabled(true);
    client.prefetch_daybreak_catalogs();
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while new.chatgpt.seen().is_empty() {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the catalog was fetched");
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert!(old.chatgpt.seen().is_empty());
    assert_eq!(new.chatgpt.seen()[0].account.as_deref(), Some("acct-new"));
}

/// A clone's own OpenAI settings apply to the requests it sends, by either
/// route, whichever clone installed the credentials and whether before or
/// after the settings were made, and never to another clone's requests.
#[tokio::test]
async fn each_clone_sends_with_its_own_settings() {
    use OpenAIRoute::{ApiKey, ChatGpt};
    for built in [true, false] {
        let endpoints = Endpoints::start().await;
        let trace = tempfile::tempdir().unwrap();
        let base = match built {
            true => LLMClient::new()
                .with_openai_client(endpoints.key("sk-own"))
                .with_chatgpt_accounts(endpoints.accounts(&["acct-one", "acct-two"])),
            false => LLMClient::new(),
        };
        // Made before the credentials are set in use.
        let setter = base
            .clone()
            .with_openai_user_agent("setter")
            .with_openai_originator("setter")
            .with_request_trace(crate::trace::RequestTrace::new(trace.path()));
        let sibling = base.clone().with_openai_user_agent("sibling");
        let plain = base.clone();
        if !built {
            setter.set_openai_route_client(endpoints.key("sk-own"));
            setter
                .set_chatgpt_accounts(endpoints.accounts(&["acct-one", "acct-two"]))
                .unwrap();
        }
        // Made after.
        let setter_after = setter.clone().with_openai_user_agent("setter-after");
        let sibling_after = plain.clone().with_openai_user_agent("sibling-after");
        let plain_after = plain.clone();
        let clones = [
            (&setter, Some("setter")),
            (&sibling, Some("sibling")),
            (&plain, None),
            (&setter_after, Some("setter-after")),
            (&sibling_after, Some("sibling-after")),
            (&plain_after, None),
        ];
        for route in [ApiKey, ChatGpt] {
            for (clone, _) in clones {
                through(clone, &sol(Some(route))).await;
            }
        }
        let expected: Vec<Option<String>> = clones
            .iter()
            .map(|(_, agent)| agent.map(String::from))
            .collect();
        for server in [&endpoints.api, &endpoints.chatgpt] {
            let agents: Vec<_> = server
                .seen()
                .into_iter()
                .map(|head| head.user_agent)
                .collect();
            assert_eq!(agents, expected, "built: {built}");
        }
        // Only the setter and its later clone trace, a call per route each.
        let calls = std::fs::read_to_string(trace.path().join("calls.jsonl")).unwrap();
        assert_eq!(calls.lines().count(), 4, "built: {built}");
        endpoints.assert_own_credentials();
    }
}

/// A model pinned to the default route keeps it when the default changes,
/// so what was sized for it and what is sent go the same way.
#[tokio::test]
async fn a_pinned_model_keeps_its_route_when_the_default_changes() {
    use OpenAIRoute::{ApiKey, ChatGpt};
    let endpoints = Endpoints::start().await;
    let client = LLMClient::new()
        .with_openai_client(endpoints.key("sk-own"))
        .with_chatgpt_accounts(endpoints.accounts(&["acct-one"]));
    for (default, other) in [(ChatGpt, ApiKey), (ApiKey, ChatGpt)] {
        client.set_openai_default_route(default);
        let pinned = client
            .pin_openai_route(Model::openai_gpt_6_2_sol())
            .unwrap();
        assert_eq!(pinned.openai_route, Some(default));
        let limit = client.max_input_tokens(&pinned).await;
        client.set_openai_default_route(other);
        assert_eq!(client.max_input_tokens(&pinned).await, limit);
        assert_eq!(client.uses_chatgpt_oauth(&pinned), default == ChatGpt);
        let mut conversation = Conversation::new(pinned);
        conversation.add_user_message("Hi.");
        let before = endpoints.counts();
        through(&client, &conversation).await;
        let after = endpoints.counts();
        let expected = match default {
            ApiKey => (before.0 + 1, before.1),
            ChatGpt => (before.0, before.1 + 1),
        };
        assert_eq!(after, expected);
    }
    // A routed model and another provider's are left as they are.
    let routed = Model::openai_gpt_6_2_sol().with_openai_route(ChatGpt);
    assert_eq!(
        client.pin_openai_route(routed).unwrap().openai_route,
        Some(ChatGpt)
    );
    let claude = client
        .pin_openai_route(Model::anthropic_claude_opus_5_5())
        .unwrap();
    assert_eq!(claude.openai_route, None);
    // Without a default route there is nothing to pin, and the error is
    // the one a request would fail with.
    let error = LLMClient::new()
        .pin_openai_route(Model::openai_gpt_6_2_sol())
        .unwrap_err();
    assert!(matches!(error, crate::Error::MissingApiKey(_)), "{error}");
    assert!(
        LLMClient::new()
            .pin_openai_route(Model::anthropic_claude_opus_5_5())
            .is_ok()
    );
    endpoints.assert_own_credentials();
}
