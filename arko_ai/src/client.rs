use crate::input_limit::ChatGptWindows;
use crate::{
    config::GenerationConfig,
    conversation::Conversation,
    error::Error,
    model::{Model, OpenAIRoute, Provider},
    providers::{self, GenerationResponse, ProviderClient, StreamEvent},
    trace::RequestTrace,
};
use futures::StreamExt;
use futures::stream::BoxStream;
use std::sync::{Arc, OnceLock};

/// Sends each conversation to its model's provider.
///
/// OpenAI models go by one of two routes ([`OpenAIRoute`]), an API key or a
/// ChatGPT login, and a client can hold both. A model that names a route
/// ([`Model::openai_route`]) is sent that way only. A model that names none
/// goes by the [default route](Self::openai_default_route). A request whose
/// route has no credentials fails and is never sent the other way.
#[derive(Clone)]
pub struct LLMClient {
    /// The API key route's client.
    openai_key: Option<providers::openai::OpenAIClient>,
    /// The ChatGPT route's client, for one login.
    openai_login: Option<providers::openai::OpenAIClient>,
    /// The ChatGPT route's account list, set instead of `openai_login` by
    /// [`with_chatgpt_accounts`](Self::with_chatgpt_accounts).
    openai_accounts: Option<providers::openai::ChatGptAccounts>,
    /// The default route a builder set, the route configured last unless
    /// [`with_openai_default_route`](Self::with_openai_default_route) names
    /// one.
    openai_default: Option<OpenAIRoute>,
    anthropic_client: Option<providers::anthropic::AnthropicClient>,
    google_client: Option<providers::google::GoogleClient>,
    openrouter_client: Option<providers::openrouter::OpenRouterClient>,
    request_trace: Option<RequestTrace>,
    openai_request_hook: Option<Arc<dyn providers::openai::OpenAIRequestHook>>,
    openai_originator: Option<String>,
    openai_user_agent: Option<String>,
    stream_idle_timeout: Option<std::time::Duration>,
    /// Daybreak on the ChatGPT login, for every request, shared by every
    /// clone (see [`daybreak`](Self::daybreak)).
    daybreak: providers::openai::Daybreak,
    /// The provider clients set while the client is in use, shared by every
    /// clone (see [`set_anthropic_client`](Self::set_anthropic_client)).
    set_clients: Arc<std::sync::RwLock<SetClients>>,
    /// The ChatGPT account list set with
    /// [`set_chatgpt_accounts`](Self::set_chatgpt_accounts), shared by every
    /// clone. It is kept here rather than in `set_clients` so that
    /// [`chatgpt_accounts`](Self::chatgpt_accounts) can lend it.
    set_accounts: Arc<OnceLock<providers::openai::ChatGptAccounts>>,
    /// Context windows raised on the ChatGPT login, shared by every clone
    /// (see [`chatgpt_windows`](Self::chatgpt_windows)).
    chatgpt_windows: ChatGptWindows,
}

/// Provider clients set with [`LLMClient::set_openai_client`] and the like.
/// Each comes before the provider's client the `LLMClient` was built with,
/// and an OpenAI client before the one built with for its route.
#[derive(Default)]
struct SetClients {
    /// The API key route's client.
    openai_key: Option<Arc<providers::openai::OpenAIClient>>,
    /// What the ChatGPT route sends with.
    openai_login: Option<SetLogin>,
    /// The default route set with
    /// [`set_openai_default_route`](LLMClient::set_openai_default_route) or
    /// [`set_openai_client`](LLMClient::set_openai_client), which comes
    /// before a builder's.
    openai_default: Option<OpenAIRoute>,
    /// The first route set while the client is in use, the default when
    /// neither a setter nor a builder names one.
    openai_first: Option<OpenAIRoute>,
    anthropic: Option<providers::anthropic::AnthropicClient>,
    google: Option<providers::google::GoogleClient>,
    openrouter: Option<providers::openrouter::OpenRouterClient>,
}

/// The OpenAI settings made on an `LLMClient`, which the OpenAI clients it
/// sends with take.
#[derive(Clone)]
struct OpenAISettings {
    request_trace: Option<RequestTrace>,
    request_hook: Option<Arc<dyn providers::openai::OpenAIRequestHook>>,
    originator: Option<String>,
    user_agent: Option<String>,
    stream_idle_timeout: Option<std::time::Duration>,
}

impl OpenAISettings {
    /// `client` with these settings. Those left unset keep the client's own.
    fn apply(
        &self,
        mut client: providers::openai::OpenAIClient,
    ) -> providers::openai::OpenAIClient {
        if self.request_trace.is_some() {
            client = client.with_request_trace(self.request_trace.clone());
        }
        if self.request_hook.is_some() {
            client = client.with_request_hook(self.request_hook.clone());
        }
        if self.originator.is_some() {
            client = client.with_originator(self.originator.clone());
        }
        if self.user_agent.is_some() {
            client = client.with_user_agent(self.user_agent.clone());
        }
        match self.stream_idle_timeout {
            Some(timeout) => client.with_stream_idle_timeout(Some(timeout)),
            None => client,
        }
    }
}

/// The ChatGPT route's sender set while the client is in use.
#[derive(Clone)]
enum SetLogin {
    Client(Arc<providers::openai::OpenAIClient>),
    /// The list in [`LLMClient::set_accounts`].
    Accounts,
}

/// What sends the requests of one route.
enum Sender<'a> {
    Client(Box<providers::openai::OpenAIClient>),
    Accounts(&'a providers::openai::ChatGptAccounts),
}

impl LLMClient {
    pub fn new() -> Self {
        Self {
            openai_key: None,
            openai_login: None,
            openai_accounts: None,
            openai_default: None,
            anthropic_client: None,
            google_client: None,
            openrouter_client: None,
            request_trace: None,
            openai_request_hook: None,
            openai_originator: None,
            openai_user_agent: None,
            stream_idle_timeout: None,
            daybreak: providers::openai::Daybreak::default(),
            set_clients: Arc::default(),
            set_accounts: Arc::default(),
            chatgpt_windows: ChatGptWindows::new(),
        }
    }

    /// Configures every provider whose credentials are in the environment.
    /// Empty values are ignored.
    ///
    /// - OpenAI's API key route uses `OPENAI_API_KEY`. Its ChatGPT route uses
    ///   ChatGPT OAuth from `OPENAI_OAUTH_ACCESS_TOKEN` and
    ///   `OPENAI_OAUTH_ACCOUNT_ID` (plus optional `OPENAI_OAUTH_REFRESH_TOKEN`)
    ///   when both are set. With both routes, the ChatGPT login is the
    ///   default route. Setting only some of the `OPENAI_OAUTH_*` variables is
    ///   an error ([`Error::AuthenticationFailed`]) rather than a silent switch
    ///   to API-key billing.
    /// - Anthropic uses `ANTHROPIC_API_KEY`.
    /// - Google uses `GOOGLE_API_KEY`, else `GEMINI_API_KEY`.
    /// - OpenRouter uses `OPENROUTER_API_KEY`.
    ///
    /// ChatGPT OAuth refresh tokens rotate. After a refresh, the token in the
    /// environment no longer works. The client checks whether
    /// `OPENAI_OAUTH_REFRESH_TOKEN` matches the token for the same account in
    /// Codex's `auth.json`. It compares SHA-256 fingerprints and looks in
    /// `$CODEX_HOME/auth.json` or, by default, `~/.codex/auth.json`.
    ///
    /// On a match the client uses the file as its credential store, as
    /// [`with_codex_auth_file`](Self::with_codex_auth_file) does. It logs
    /// this at info level and saves rotated tokens to the file so Codex stays
    /// signed in. Otherwise the client keeps rotated tokens only in memory
    /// and logs a warning on the first rotation. Save them from
    /// [`openai_chatgpt_oauth_credentials`](Self::openai_chatgpt_oauth_credentials)
    /// or load credentials with
    /// [`CodexAuthFile`](crate::codex_auth::CodexAuthFile) and
    /// [`with_codex_auth_file`](Self::with_codex_auth_file). Without a
    /// refresh token the client uses the access token until the server
    /// rejects it.
    ///
    /// The library reads no environment variables unless this is called. The
    /// Codex `auth.json` is read only when `OPENAI_OAUTH_REFRESH_TOKEN` is set.
    pub fn from_env() -> Result<Self, Error> {
        Self::from_env_with(|name| std::env::var(name).ok())
    }

    /// [`from_env`](Self::from_env), reading each variable (and, to locate
    /// the Codex `auth.json`, `CODEX_HOME`, `HOME`, and `USERPROFILE`) through
    /// `lookup`. A lookup that returns `None` for some names hides them. An
    /// application that takes ChatGPT OAuth credentials from a file can hide
    /// the `OPENAI_OAUTH_*` variables so they are not read at all.
    pub fn from_env_with(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, Error> {
        let var = |name: &str| lookup(name).filter(|value| !value.trim().is_empty());
        let mut client = Self::new();
        let oauth = [
            "OPENAI_OAUTH_ACCESS_TOKEN",
            "OPENAI_OAUTH_ACCOUNT_ID",
            "OPENAI_OAUTH_REFRESH_TOKEN",
        ]
        .map(|name| (name, var(name)));
        // The key first, so that a login configured after it is the default.
        if let Some(key) = var("OPENAI_API_KEY") {
            client = client.with_openai_api_key(&key);
        }
        match &oauth {
            [
                (_, Some(access_token)),
                (_, Some(account_id)),
                (_, refresh_token),
            ] => {
                client = client.with_chatgpt_oauth_from_env(
                    access_token,
                    refresh_token.as_deref(),
                    account_id,
                    &lookup,
                )?;
            }
            [(_, None), (_, None), (_, None)] => {}
            partial => {
                let set: Vec<&str> = partial
                    .iter()
                    .filter(|(_, value)| value.is_some())
                    .map(|(name, _)| *name)
                    .collect();
                return Err(Error::AuthenticationFailed(format!(
                    "ChatGPT OAuth needs both OPENAI_OAUTH_ACCESS_TOKEN and OPENAI_OAUTH_ACCOUNT_ID, but only {} {} set. Set both, or unset the OPENAI_OAUTH_* variables to use OPENAI_API_KEY.",
                    set.join(" and "),
                    if set.len() == 1 { "is" } else { "are" }
                )));
            }
        }
        if let Some(key) = var("ANTHROPIC_API_KEY") {
            client = client.with_anthropic_api_key(&key);
        }
        if let Some(key) = var("GOOGLE_API_KEY").or_else(|| var("GEMINI_API_KEY")) {
            client = client.with_google_api_key(&key);
        }
        if let Some(key) = var("OPENROUTER_API_KEY") {
            client = client.with_openrouter_api_key(&key);
        }
        Ok(client)
    }

    /// ChatGPT OAuth credentials from the environment, kept in step with the
    /// Codex `auth.json` when it holds the same refresh token, otherwise in
    /// memory with a warning at the first rotation.
    fn with_chatgpt_oauth_from_env(
        self,
        access_token: &str,
        refresh_token: Option<&str>,
        account_id: &str,
        lookup: &impl Fn(&str) -> Option<String>,
    ) -> Result<Self, Error> {
        if let Some(refresh_token) = refresh_token
            && let Some(file) = codex_file_holding(refresh_token, account_id, lookup)
        {
            log::info!(
                "arko_ai: OPENAI_OAUTH_REFRESH_TOKEN is the refresh token in {}. Using that file for the ChatGPT OAuth credentials, so rotated tokens are saved to it and Codex stays signed in",
                file.path().display()
            );
            return self.with_codex_auth_file(&file);
        }
        let client = providers::openai::OpenAIClient::new_chatgpt_oauth(
            access_token,
            refresh_token,
            account_id,
        );
        let client = if refresh_token.is_some() {
            client.with_unsaved_rotation_warning()
        } else {
            client
        };
        Ok(self.with_openai_client(client))
    }

    /// Whether a provider client is configured for `provider`, by a builder
    /// or set while the client is in use. For OpenAI, whether either route
    /// has one ([`has_openai_route`](Self::has_openai_route)).
    pub fn has_provider(&self, provider: &Provider) -> bool {
        if *provider == Provider::OpenAI {
            return self.has_openai_route(OpenAIRoute::ApiKey)
                || self.has_openai_route(OpenAIRoute::ChatGpt);
        }
        let is_set = {
            let set = self.read_set_clients();
            match provider {
                Provider::Anthropic => set.anthropic.is_some(),
                Provider::Google => set.google.is_some(),
                Provider::OpenRouter => set.openrouter.is_some(),
                Provider::OpenAI | Provider::ClaudeCode | Provider::Antigravity => false,
            }
        };
        is_set || self.get_provider(provider).is_ok()
    }

    /// Sends `originator: <originator>` with every OpenAI request, naming
    /// your application to the ChatGPT backend. Nothing is sent by default.
    /// Use your own application's name, never another client's. Applies to
    /// the OpenAI provider whether configured before or after this call.
    pub fn with_openai_originator(mut self, originator: impl Into<String>) -> Self {
        self.openai_originator = Some(originator.into());
        self.reconfigure_openai();
        self
    }

    /// Sends `User-Agent: <user_agent>` with every OpenAI request. Nothing is
    /// sent by default. Applies to the OpenAI provider whether configured
    /// before or after this call.
    pub fn with_openai_user_agent(mut self, user_agent: impl Into<String>) -> Self {
        self.openai_user_agent = Some(user_agent.into());
        self.reconfigure_openai();
        self
    }

    /// Writes every model request and response to `trace` for debugging.
    /// See [`RequestTrace`]. Applies to providers configured before or after
    /// this call. Currently implemented for the OpenAI provider only. The
    /// first request to another provider logs a warning (once per provider)
    /// that it is not traced.
    pub fn with_request_trace(mut self, trace: RequestTrace) -> Self {
        self.request_trace = Some(trace);
        self.reconfigure_openai();
        self
    }

    /// Cuts a streamed response off once no data has arrived for `timeout`,
    /// on every provider, whether configured before or after this call.
    /// Off by default, so there is no timeout on a response while its
    /// connection stays open.
    ///
    /// Models can reason for a long time without sending anything. GPT Pro
    /// models can think for over an hour, and a stream may carry no event
    /// until the reasoning ends. A timeout shorter than that cuts healthy
    /// responses off. They then fail with [`Error::StreamTruncated`], which
    /// is transient, so a caller that retries (such as the arko_agents
    /// runtime) sends them again, paying for the work again. If you set one,
    /// make it generous, well above the longest silent stretch the models you
    /// use can have (for example two hours).
    ///
    /// Only the time between data on a streamed response counts, from its
    /// first byte of body on. There is no total deadline, the wait for the
    /// response to start (its status and headers) is not covered, and
    /// responses that don't stream (`generate_text`, except over ChatGPT
    /// OAuth, whose backend always streams) are unaffected. Connecting stays
    /// bounded by its own 30-second timeout. The setting is never sent to
    /// the model.
    pub fn with_stream_idle_timeout(mut self, timeout: std::time::Duration) -> Self {
        self.stream_idle_timeout = Some(timeout);
        self.reconfigure_openai();
        self.anthropic_client = self
            .anthropic_client
            .take()
            .map(|client| client.with_stream_idle_timeout(Some(timeout)));
        self.google_client = self
            .google_client
            .take()
            .map(|client| client.with_stream_idle_timeout(Some(timeout)));
        self.openrouter_client = self
            .openrouter_client
            .take()
            .map(|client| client.with_stream_idle_timeout(Some(timeout)));
        self
    }

    /// Applies the stream idle timeout set on this `LLMClient`, if any, to a
    /// provider client. Otherwise the client keeps its own.
    fn idle<T>(&self, client: T, apply: impl FnOnce(T, Option<std::time::Duration>) -> T) -> T {
        match self.stream_idle_timeout {
            Some(timeout) => apply(client, Some(timeout)),
            None => client,
        }
    }

    /// Installs a hook that can adjust each OpenAI request. See
    /// [`OpenAIRequestHook`](providers::openai::OpenAIRequestHook).
    pub fn with_openai_request_hook(
        mut self,
        hook: Arc<dyn providers::openai::OpenAIRequestHook>,
    ) -> Self {
        self.openai_request_hook = Some(hook);
        self.reconfigure_openai();
        self
    }

    /// Applies the OpenAI settings made on this `LLMClient` to the OpenAI
    /// clients built with, which are this clone's own. An account list is
    /// shared with other clones and stays as it is. Each request applies the
    /// settings of the clone that sends it to the account it goes to.
    fn reconfigure_openai(&mut self) {
        if let Some(client) = self.openai_key.take() {
            self.openai_key = Some(self.configure_openai(client));
        }
        if let Some(client) = self.openai_login.take() {
            self.openai_login = Some(self.configure_openai(client));
        }
    }

    /// What sends the requests of `route`: the client or account list set
    /// for it while the client is in use, else the one built with, with this
    /// client's OpenAI settings. Clones share credentials.
    fn sender(&self, route: OpenAIRoute) -> Option<Sender<'_>> {
        let set = match route {
            OpenAIRoute::ApiKey => self
                .read_set_clients()
                .openai_key
                .clone()
                .map(SetLogin::Client),
            OpenAIRoute::ChatGpt => self.read_set_clients().openai_login.clone(),
        };
        match set {
            Some(SetLogin::Client(client)) => {
                return Some(Sender::Client(Box::new(
                    self.configure_openai((*client).clone()),
                )));
            }
            Some(SetLogin::Accounts) => {
                if let Some(accounts) = self.set_accounts.get() {
                    return Some(Sender::Accounts(accounts));
                }
            }
            None => {}
        }
        match (route, &self.openai_accounts) {
            (OpenAIRoute::ApiKey, _) => self.openai_key.clone().map(Box::new).map(Sender::Client),
            (OpenAIRoute::ChatGpt, Some(accounts)) => Some(Sender::Accounts(accounts)),
            (OpenAIRoute::ChatGpt, None) => {
                self.openai_login.clone().map(Box::new).map(Sender::Client)
            }
        }
    }

    /// Whether requests sent by `route` have credentials of that route, built
    /// with or set while the client is in use. A client whose credentials
    /// were replaced with the other kind after it was put in place doesn't
    /// count, since it refuses the route's requests.
    pub fn has_openai_route(&self, route: OpenAIRoute) -> bool {
        match self.sender(route) {
            Some(Sender::Client(client)) => client.route() == route,
            Some(Sender::Accounts(accounts)) => accounts
                .accounts()
                .iter()
                .any(|account| account.client().route() == route),
            None => false,
        }
    }

    /// The route of OpenAI models that name none. It is the one set with
    /// [`set_openai_default_route`](Self::set_openai_default_route) or
    /// [`set_openai_client`](Self::set_openai_client), else the one a
    /// builder set (the route configured last, unless
    /// [`with_openai_default_route`](Self::with_openai_default_route) names
    /// one), else the first route set while the client is in use. `None`
    /// when none of them is.
    pub fn openai_default_route(&self) -> Option<OpenAIRoute> {
        let (set, first) = {
            let set = self.read_set_clients();
            (set.openai_default, set.openai_first)
        };
        set.or(self.openai_default).or(first)
    }

    /// Sends OpenAI models that name no route by `route`, whichever was
    /// configured last. Requests fail while `route` has no credentials.
    pub fn with_openai_default_route(mut self, route: OpenAIRoute) -> Self {
        self.openai_default = Some(route);
        self
    }

    /// Sets the default route of this `LLMClient` and of every clone of it,
    /// made before or after, from their next request. It comes before the
    /// one a builder set.
    pub fn set_openai_default_route(&self, route: OpenAIRoute) {
        self.write_set_clients().openai_default = Some(route);
    }

    /// The route `model`'s requests take, its own or the default. `None`
    /// for a model that names none on a client without a default route.
    fn route_of(&self, model: &Model) -> Option<OpenAIRoute> {
        model.openai_route.or_else(|| self.openai_default_route())
    }

    /// `model`, an OpenAI model that names no route, with the default route
    /// as of now ([`openai_default_route`](Self::openai_default_route)).
    /// Other models are returned as they are.
    ///
    /// The default can change while a request is under way. A caller that
    /// sizes a request (its input limit, output limit, or cache lifetime)
    /// and then sends it pins the model first and uses the pinned model for
    /// every step and retry, so they all go one way. The client's own entry
    /// points read the default once per request.
    ///
    /// # Errors
    ///
    /// [`Error::MissingApiKey`] for an OpenAI model that names no route on a
    /// client without a default route, as a request would fail. A route
    /// added before the request is sent doesn't change that.
    pub fn pin_openai_route(&self, mut model: Model) -> Result<Model, Error> {
        if model.provider == Provider::OpenAI && model.openai_route.is_none() {
            let route = self
                .openai_default_route()
                .ok_or_else(|| Error::MissingApiKey("OpenAI".to_string()))?;
            model.openai_route = Some(route);
        }
        Ok(model)
    }

    /// Whether `model`'s requests go by the ChatGPT route, to the ChatGPT
    /// backend, which takes no output limit. It answers by the route alone,
    /// whether or not its credentials are present
    /// ([`has_openai_route`](Self::has_openai_route)). `false` for a model of
    /// another provider, and for one that names no route on a client
    /// without a default route.
    pub fn uses_chatgpt_oauth(&self, model: &Model) -> bool {
        model.provider == Provider::OpenAI && self.route_of(model) == Some(OpenAIRoute::ChatGpt)
    }

    /// Whether the default route is a ChatGPT login with credentials.
    fn default_uses_chatgpt_oauth(&self) -> bool {
        self.openai_default_route() == Some(OpenAIRoute::ChatGpt)
            && self.has_openai_route(OpenAIRoute::ChatGpt)
    }

    /// The client of the ChatGPT login the next request would go with,
    /// which the OAuth methods act on whatever the default route is.
    fn login(&self) -> Option<providers::openai::OpenAIClient> {
        match self.sender(OpenAIRoute::ChatGpt)? {
            Sender::Client(client) => Some(*client),
            Sender::Accounts(accounts) => Some(self.configure_openai(accounts.preferred_client())),
        }
    }

    /// Returns the original API key error when a refresh finds only a key.
    fn no_login(&self) -> Error {
        match self.has_openai_route(OpenAIRoute::ApiKey) {
            true => Error::InvalidRequest(
                "Cannot refresh OAuth token. Client is using API key auth".into(),
            ),
            false => Error::MissingApiKey("OpenAI".to_string()),
        }
    }

    /// What sends `model`'s requests, by its route, or why nothing does.
    fn openai_sender(&self, model: &Model) -> Result<(OpenAIRoute, Sender<'_>), Error> {
        let route = self
            .route_of(model)
            .ok_or_else(|| Error::MissingApiKey("OpenAI".to_string()))?;
        let sender = self.sender(route).ok_or_else(|| {
            Error::MissingApiKey(format!(
                "OpenAI. {} is sent with {}, and this client has none",
                model.id,
                providers::openai::route_words(route)
            ))
        })?;
        Ok((route, sender))
    }

    /// Whether OpenAI requests of models that name no route go to the
    /// ChatGPT backend with a ChatGPT login, which takes no output limit.
    /// `false` without credentials for the default route.
    #[deprecated(
        since = "0.7.0",
        note = "answers for the default route only. Use uses_chatgpt_oauth, which answers for a model"
    )]
    pub async fn openai_uses_chatgpt_oauth(&self) -> bool {
        self.default_uses_chatgpt_oauth()
    }

    /// Applies the OpenAI settings made on this `LLMClient`. Settings left
    /// unset keep the OpenAI client's own, so a client installed with
    /// [`with_openai_client`](Self::with_openai_client) keeps its trace,
    /// hook, originator, and User-Agent.
    fn configure_openai(
        &self,
        client: providers::openai::OpenAIClient,
    ) -> providers::openai::OpenAIClient {
        self.openai_settings().apply(client)
    }

    fn openai_settings(&self) -> OpenAISettings {
        OpenAISettings {
            request_trace: self.request_trace.clone(),
            request_hook: self.openai_request_hook.clone(),
            originator: self.openai_originator.clone(),
            user_agent: self.openai_user_agent.clone(),
            stream_idle_timeout: self.stream_idle_timeout,
        }
    }

    /// This client's OpenAI settings for the account a request to a ChatGPT
    /// account list goes to. The list is shared by clones, so each request
    /// applies the settings of the clone that sends it.
    fn account_settings(&self) -> providers::openai::ClientSettings {
        let settings = self.openai_settings();
        Arc::new(move |client| settings.apply(client))
    }

    /// Puts `client` in its route's place, replacing the client or account
    /// list built with for that route, and makes the route the default.
    fn put_openai(&mut self, client: providers::openai::OpenAIClient) {
        let route = client.route();
        let client = self.configure_openai(client);
        match route {
            OpenAIRoute::ApiKey => self.openai_key = Some(client),
            OpenAIRoute::ChatGpt => {
                self.openai_accounts = None;
                self.openai_login = Some(client);
            }
        }
        self.openai_default = Some(route);
    }

    /// Configures the API key route with `key`, and makes it the default
    /// route.
    pub fn with_openai_api_key(mut self, key: &str) -> Self {
        self.put_openai(providers::openai::OpenAIClient::new(key));
        self
    }

    /// Configures the ChatGPT route with a ChatGPT OAuth login, and makes it
    /// the default route.
    ///
    /// Requests will be sent to the Codex endpoint at
    /// `chatgpt.com/backend-api/codex/responses` using the provided OAuth
    /// credentials instead of the standard API key endpoint.
    ///
    /// # Token refresh
    ///
    /// Access tokens expire periodically (~1 hour). When a `refresh_token`
    /// is provided, call [`refresh_openai_oauth_token`](Self::refresh_openai_oauth_token)
    /// to obtain a fresh access token, or
    /// [`refresh_openai_oauth_token_if_expiring`](Self::refresh_openai_oauth_token_if_expiring)
    /// to refresh proactively. The `arko_agents` runtime refreshes
    /// automatically before each LLM call.
    /// If the server rejects an OAuth request with HTTP 401 `token_expired`
    /// before that expiry, the provider refreshes once and resends the request.
    /// Other authentication failures and a second rejection return to the
    /// caller (with a credential store, such as a Codex `auth.json`, any 401
    /// first re-reads the store, and newer tokens there get one resend).
    pub fn with_openai_chatgpt_oauth(
        self,
        access_token: &str,
        refresh_token: Option<&str>,
        account_id: &str,
    ) -> Self {
        self.with_openai_chatgpt_oauth_rate_limit_retries(
            access_token,
            refresh_token,
            account_id,
            false,
        )
    }

    /// Configures ChatGPT OAuth with an explicit OAuth rate-limit policy.
    ///
    /// When `retry_rate_limits` is true, HTTP 429 responses from the OAuth
    /// token endpoint to an explicit
    /// [`refresh_openai_oauth_token`](Self::refresh_openai_oauth_token) call
    /// wait for the advertised reset when available and otherwise use
    /// bounded exponential backoff, for up to 8 retries. See
    /// [`OpenAIClient::with_oauth_rate_limit_retries`](providers::openai::OpenAIClient::with_oauth_rate_limit_retries).
    /// The refreshes requests make on their own, including those of the
    /// arko_agents runtime, never wait. Their 429 goes to the agent's own
    /// rate-limit recovery.
    pub fn with_openai_chatgpt_oauth_rate_limit_retries(
        mut self,
        access_token: &str,
        refresh_token: Option<&str>,
        account_id: &str,
        retry_rate_limits: bool,
    ) -> Self {
        self.put_openai(
            providers::openai::OpenAIClient::new_chatgpt_oauth(
                access_token,
                refresh_token,
                account_id,
            )
            .with_oauth_rate_limit_retries(retry_rate_limits),
        );
        self
    }

    /// Configures the ChatGPT route with the ChatGPT OAuth credentials in a
    /// Codex `auth.json`, kept in step with the file, and makes it the
    /// default route. Every token refresh
    /// first re-reads it (adopting tokens Codex refreshed, for the same
    /// account only) and rotated tokens are written back at once. See
    /// [`CodexAuthFile::openai_client`](crate::codex_auth::CodexAuthFile::openai_client)
    /// and [`CodexAuthStore`](crate::codex_auth::CodexAuthStore).
    pub fn with_codex_auth_file(
        mut self,
        file: &crate::codex_auth::CodexAuthFile,
    ) -> Result<Self, Error> {
        self.put_openai(file.openai_client()?);
        Ok(self)
    }

    /// Configures the route of `auth` with a pre-constructed [`OpenAIAuth`]
    /// value, allowing full control over the authentication method, and
    /// makes it the default route.
    ///
    /// [`OpenAIAuth`]: crate::providers::openai::OpenAIAuth
    pub fn with_openai_auth(mut self, auth: providers::openai::OpenAIAuth) -> Self {
        self.put_openai(providers::openai::OpenAIClient::with_auth(auth));
        self
    }

    /// Replaces the credentials of the route `auth` belongs to
    /// ([`OpenAIAuth::route`](providers::openai::OpenAIAuth::route)) in
    /// place, whichever route is the default. The other route keeps its
    /// credentials.
    ///
    /// Because all clones of `LLMClient` share the same internal
    /// credential slot (via `Arc<RwLock<OpenAIAuth>>`), this update is
    /// visible to every clone immediately. Requests already in flight
    /// are unaffected — they snapshot credentials at the start of each
    /// call.
    ///
    /// # Errors
    ///
    /// Returns [`Error::MissingApiKey`] when that route has no client, and
    /// [`Error::InvalidRequest`] when it has a list of ChatGPT accounts
    /// (update an account's own client instead). Nothing changes then. To
    /// add a route, use [`set_openai_route_client`](Self::set_openai_route_client).
    pub async fn update_openai_auth(
        &self,
        auth: providers::openai::OpenAIAuth,
    ) -> Result<(), Error> {
        let route = auth.route();
        match self.sender(route) {
            Some(Sender::Client(client)) => {
                client.update_auth(auth).await;
                Ok(())
            }
            Some(Sender::Accounts(_)) => Err(Error::InvalidRequest(
                "The OpenAI provider has several ChatGPT accounts. Update an account's own client (ChatGptAccount::client)".into(),
            )),
            None => Err(Error::MissingApiKey(format!(
                "OpenAI. This client has no route that signs in with {}",
                providers::openai::route_words(route)
            ))),
        }
    }

    /// Returns `true` if OpenAI models that name no route are sent with a
    /// ChatGPT login, and `false` without credentials for the default route
    /// or when it is the API key's.
    #[deprecated(
        since = "0.7.0",
        note = "answers for the default route only. Use uses_chatgpt_oauth, which answers for a model"
    )]
    pub async fn is_openai_chatgpt_oauth(&self) -> bool {
        self.default_uses_chatgpt_oauth()
    }

    /// Returns a snapshot of the active ChatGPT OAuth credentials, those of
    /// the ChatGPT route whatever the default route is.
    ///
    /// This permits a long-running host to persist rotated refresh tokens
    /// without exposing provider internals. Clients without a ChatGPT login
    /// return `None`.
    ///
    /// A refresh in flight on this client (or a clone) is waited for because it
    /// holds the credentials until its new tokens are installed and stored.
    /// A refresh finishes even when its caller is dropped, but a Tokio
    /// runtime shutting down cancels it, and tokens it had not stored yet are
    /// lost (the previous refresh token no longer works). A host that must
    /// not lose them stops starting refreshes (finishes or cancels its agent
    /// runs) and then awaits this before shutting the runtime down. Clients
    /// built separately (even from one Codex `auth.json`) are awaited one by
    /// one.
    pub async fn openai_chatgpt_oauth_credentials(
        &self,
    ) -> Option<providers::openai::ChatGptOAuthCredentials> {
        match self.login() {
            Some(client) => client.chatgpt_oauth_credentials().await,
            None => None,
        }
    }

    /// How long the provider keeps the prompt cache of this client's requests
    /// for `model` with `config` after their last use, for a conversation
    /// with caching enabled (the default). See
    /// [`prompt_cache_lifetime`](crate::prompt_cache::prompt_cache_lifetime).
    /// For OpenAI models it depends on the model's route, API key or ChatGPT
    /// login ([`uses_chatgpt_oauth`](Self::uses_chatgpt_oauth)).
    pub async fn prompt_cache_lifetime(
        &self,
        model: &Model,
        config: &GenerationConfig,
    ) -> crate::prompt_cache::PromptCacheLifetime {
        let chatgpt_oauth = self.uses_chatgpt_oauth(model);
        crate::prompt_cache::prompt_cache_lifetime(model, config, chatgpt_oauth)
    }

    /// The most input tokens this client's requests to `model` may carry.
    /// See [`effective_max_input_tokens`](crate::input_limit::effective_max_input_tokens).
    /// For OpenAI models it depends on the model's route, API key or ChatGPT
    /// login ([`uses_chatgpt_oauth`](Self::uses_chatgpt_oauth)), and on the
    /// ChatGPT login on the window set for the model
    /// ([`chatgpt_windows`](Self::chatgpt_windows)).
    pub async fn max_input_tokens(&self, model: &Model) -> Option<usize> {
        let chatgpt_oauth = self.uses_chatgpt_oauth(model);
        self.chatgpt_windows
            .effective_max_input_tokens(model, chatgpt_oauth)
    }

    /// The context windows raised on the ChatGPT login, by model ID, for this
    /// client and every clone of it. A window set here applies from the next
    /// request to [`max_input_tokens`](Self::max_input_tokens), which the
    /// agent runtime's overflow guard reads, and to the context window the
    /// responses report ([`ModelCallUsage::max_input_tokens`](crate::usage::ModelCallUsage::max_input_tokens)).
    pub fn chatgpt_windows(&self) -> &ChatGptWindows {
        &self.chatgpt_windows
    }

    /// Uses `windows` in place of this client's own
    /// [`chatgpt_windows`](Self::chatgpt_windows), for a host that keeps one
    /// set of windows for several clients.
    pub fn with_chatgpt_windows(mut self, windows: ChatGptWindows) -> Self {
        self.chatgpt_windows = windows;
        self
    }

    /// Measures `response`, a reply of `model`, against the window raised
    /// for the model in `windows`, in place of the default the provider
    /// reports, when it came over the ChatGPT login. The response says which
    /// way it went (the OpenAI client bills ChatGPT OAuth calls to the
    /// subscription), so a client replaced while the call waited can't
    /// mislead it.
    fn apply_window(windows: &ChatGptWindows, model: &Model, response: &mut GenerationResponse) {
        if model.provider != Provider::OpenAI
            || response.usage.billing != crate::usage::BillingKind::Subscription
            || windows.get(&model.id).is_none()
        {
            return;
        }
        if let Some(window) = windows.effective_max_input_tokens(model, true) {
            response.model_call_usage.set_max_input_tokens(window);
        }
    }

    /// Replaces the ChatGPT OAuth credentials only if the client still holds
    /// `expected`. Returns whether it did.
    pub(crate) async fn replace_openai_chatgpt_credentials(
        &self,
        expected: &providers::openai::ChatGptOAuthCredentials,
        new: providers::openai::ChatGptOAuthCredentials,
    ) -> bool {
        match self.login() {
            Some(client) => client.replace_chatgpt_credentials(expected, new).await,
            None => false,
        }
    }

    /// Returns `true` if the ChatGPT login's access token is expired or will
    /// expire within the given margin, whatever the default route is.
    ///
    /// Returns `false` if the client has no ChatGPT login. Returns `true` if
    /// the token cannot be parsed (conservative — triggers refresh).
    pub async fn is_openai_token_expired(&self, margin: std::time::Duration) -> bool {
        match self.login() {
            Some(client) => client.is_oauth_token_expired(margin).await,
            None => false,
        }
    }

    /// Refreshes the ChatGPT login's OAuth access token using the stored
    /// refresh token and the client's internal HTTP client, whatever the
    /// default route is.
    ///
    /// This method does **not** require the caller to supply a
    /// `reqwest::Client`, making it suitable for crates that do not
    /// depend on reqwest (such as `arko_agents`).
    ///
    /// On success, the new credentials are written to the shared credential
    /// slot. All clones of this `LLMClient` will use the new access token
    /// for subsequent requests. A call that waits while another refresh
    /// replaces the credentials returns those instead of refreshing again.
    ///
    /// Once the refresh request is sent, the refresh completes even if this
    /// future is dropped, though not through a runtime shutdown (see
    /// [`openai_chatgpt_oauth_credentials`](Self::openai_chatgpt_oauth_credentials)).
    /// The request times out after 60 seconds with a retryable error.
    ///
    /// # Errors
    ///
    /// - [`Error::MissingApiKey`] if no OpenAI client is configured.
    /// - [`Error::AuthenticationFailed`] if no refresh token is stored.
    /// - [`Error::InvalidRequest`] if the client has an API key and no
    ///   ChatGPT login.
    /// - [`Error::ProviderError`] if the token endpoint returns an error.
    /// - [`Error::HttpError`] if the request fails or times out.
    pub async fn refresh_openai_oauth_token(
        &self,
    ) -> Result<providers::openai::OAuthRefreshResult, Error> {
        match self.login() {
            Some(client) => client.refresh_oauth_token().await,
            None => Err(self.no_login()),
        }
    }

    /// Refresh once, bypassing provider-level retries so an agent can enforce
    /// its shared recovery deadline and respond to cancellation.
    pub async fn refresh_openai_oauth_token_once(
        &self,
    ) -> Result<providers::openai::OAuthRefreshResult, Error> {
        match self.login() {
            Some(client) => client.refresh_oauth_token_once().await,
            None => Err(self.no_login()),
        }
    }

    /// Refreshes the ChatGPT login's OAuth credentials if the access token
    /// expires within `margin`, whatever the default route is, with at most
    /// one refresh request (no
    /// provider-level retries, like
    /// [`refresh_openai_oauth_token_once`](Self::refresh_openai_oauth_token_once)).
    ///
    /// Use this instead of checking [`is_openai_token_expired`](Self::is_openai_token_expired)
    /// and then refreshing. Two tasks sharing a client could both see an
    /// expiring token and rotate it twice. Here the decision is made under
    /// the credential lock, after re-reading the credential store (such as a
    /// Codex `auth.json`), so concurrent calls refresh once.
    ///
    /// Returns `Ok(Some(_))` if this call refreshed the credentials or
    /// adopted new ones from the credential store. Returns `Ok(None)` for a
    /// client without a ChatGPT login or if the credentials won't expire
    /// within `margin`. That includes credentials another caller just
    /// refreshed.
    ///
    /// Without a refresh token, this method returns `Ok(None)`. The client
    /// keeps using the credentials until the server rejects them. The
    /// rejected request fails with [`Error::AuthenticationFailed`]. See
    /// [`OpenAIClient::refresh_oauth_token_if_expiring`](providers::openai::OpenAIClient::refresh_oauth_token_if_expiring).
    pub async fn refresh_openai_oauth_token_if_expiring(
        &self,
        margin: std::time::Duration,
    ) -> Result<Option<providers::openai::OAuthRefreshResult>, Error> {
        match self.login() {
            Some(client) => client.refresh_oauth_token_if_expiring(margin).await,
            None => Ok(None),
        }
    }

    /// [`refresh_openai_oauth_token_if_expiring`](Self::refresh_openai_oauth_token_if_expiring)
    /// when `model`'s requests go with the ChatGPT login
    /// ([`uses_chatgpt_oauth`](Self::uses_chatgpt_oauth)). `Ok(None)` for
    /// other models, which leave the login alone. Pass the model the request
    /// will be sent with, pinned ([`pin_openai_route`](Self::pin_openai_route)).
    pub async fn refresh_openai_oauth_token_if_expiring_for(
        &self,
        model: &Model,
        margin: std::time::Duration,
    ) -> Result<Option<providers::openai::OAuthRefreshResult>, Error> {
        if !self.uses_chatgpt_oauth(model) {
            return Ok(None);
        }
        self.refresh_openai_oauth_token_if_expiring(margin).await
    }

    pub fn with_anthropic_api_key(self, key: &str) -> Self {
        self.with_anthropic_client(providers::anthropic::AnthropicClient::new(key))
    }

    pub fn with_google_api_key(self, key: &str) -> Self {
        self.with_google_client(providers::google::GoogleClient::new(key))
    }

    /// Configures OpenRouter with an API key and default options. See
    /// [`with_openrouter_client`](Self::with_openrouter_client) for a client
    /// with default options, attribution, or a different base URL.
    pub fn with_openrouter_api_key(self, key: &str) -> Self {
        self.with_openrouter_client(providers::openrouter::OpenRouterClient::new(key))
    }

    /// Installs a preconfigured OpenRouter client.
    pub fn with_openrouter_client(
        mut self,
        client: providers::openrouter::OpenRouterClient,
    ) -> Self {
        self.openrouter_client = Some(self.idle(
            client,
            providers::openrouter::OpenRouterClient::with_stream_idle_timeout,
        ));
        self
    }

    /// Daybreak on the ChatGPT login, which every OpenAI request of this
    /// client and its clones goes by, whichever account sends it. A host
    /// sets a default or a model's own setting here for all its agents at
    /// once. Until then, requests name no cyber access program. A config
    /// with its own [`GenerationConfig::openai_daybreak`] uses that instead.
    pub fn daybreak(&self) -> &providers::openai::Daybreak {
        &self.daybreak
    }

    /// Uses `daybreak` in place of this client's own
    /// [`daybreak`](Self::daybreak), for a host that keeps one for several
    /// clients.
    pub fn with_daybreak(mut self, daybreak: providers::openai::Daybreak) -> Self {
        self.daybreak = daybreak;
        self
    }

    /// The models offering Daybreak on the ChatGPT login the next request
    /// would use, sorted by catalog ID. `None` without a ChatGPT login or
    /// a current catalog. Fetches the catalog if needed.
    pub async fn daybreak_models(&self) -> Option<Vec<String>> {
        self.login()?.daybreak_models(&self.daybreak).await
    }

    /// Fetches the Codex model catalog of each ChatGPT login this client
    /// sends with, in the background, so the first request rarely waits for
    /// it. Nothing happens until [`daybreak`](Self::daybreak) is turned on or
    /// off. Call it on a tokio runtime.
    pub fn prefetch_daybreak_catalogs(&self) {
        if !self.daybreak.is_set() {
            return;
        }
        let clients: Vec<providers::openai::OpenAIClient> = match self.sender(OpenAIRoute::ChatGpt)
        {
            Some(Sender::Client(client)) => vec![*client],
            Some(Sender::Accounts(accounts)) => accounts
                .accounts()
                .iter()
                .map(|account| self.configure_openai(account.client().clone()))
                .collect(),
            None => Vec::new(),
        };
        for client in clients {
            let daybreak = self.daybreak.clone();
            tokio::spawn(async move { client.prefetch_catalog(&daybreak).await });
        }
    }

    /// `config` with this client's Daybreak setting, unless it has its own.
    fn with_session_settings(&self, mut config: GenerationConfig) -> GenerationConfig {
        if config.openai_daybreak.is_none() {
            config.openai_daybreak = Some(self.daybreak.clone());
        }
        config
    }

    /// The OpenRouter client the `LLMClient` was built with, for catalog
    /// access ([`fetch_models`](providers::openrouter::OpenRouterClient::fetch_models),
    /// [`model`](providers::openrouter::OpenRouterClient::model)).
    pub fn openrouter(&self) -> Option<&providers::openrouter::OpenRouterClient> {
        self.openrouter_client.as_ref()
    }

    pub fn new_conversation(&self, model: Model) -> Conversation {
        Conversation::new(model)
    }

    /// Configures the ChatGPT route with an ordered list of ChatGPT OAuth
    /// accounts, first preferred, and makes it the default route. A request
    /// an account's usage limit (or credits) refuses goes to the next account
    /// at once, and requests move back as soon as a higher account is usable
    /// again. Requests never move to the API key route. See
    /// [`ChatGptAccounts`](providers::openai::ChatGptAccounts).
    ///
    /// The list keeps its clients as given, and clones of this `LLMClient`
    /// share it. The OpenAI settings of the clone that sends a request
    /// (originator, User-Agent, trace, hook, idle timeout) apply to that
    /// request, whichever account it goes to, and to the token refresh and
    /// usage checks it makes. Settings the clone leaves unset keep the
    /// account client's own. A check made with
    /// [`check_now`](providers::openai::ChatGptAccounts::check_now) goes with
    /// the clients as given.
    ///
    /// The OAuth methods ([`refresh_openai_oauth_token_if_expiring`](Self::refresh_openai_oauth_token_if_expiring),
    /// [`openai_chatgpt_oauth_credentials`](Self::openai_chatgpt_oauth_credentials)
    /// and the others) act on the account the next request would go to.
    /// Each account refreshes its own credentials before it is used, and
    /// with a Codex `auth.json` keeps its file in step.
    pub fn with_chatgpt_accounts(mut self, accounts: providers::openai::ChatGptAccounts) -> Self {
        self.openai_login = None;
        self.openai_accounts = Some(accounts);
        self.openai_default = Some(OpenAIRoute::ChatGpt);
        self
    }

    /// Sets the ChatGPT route's account list for this `LLMClient` and every
    /// clone of it, made before or after, as
    /// [`set_openai_route_client`](Self::set_openai_route_client) sets a
    /// client, and leaves the default route as it is. It comes before a
    /// ChatGPT login the client was built with and replaces a login client
    /// set before. The list keeps its clients as given, and each clone's
    /// requests through it take that clone's OpenAI settings, as described
    /// for [`with_chatgpt_accounts`](Self::with_chatgpt_accounts).
    /// [`chatgpt_accounts`](Self::chatgpt_accounts) returns it from then on.
    ///
    /// A list set before is kept, and takes the entries of `accounts` in
    /// place as [`ChatGptAccounts::set_accounts`](providers::openai::ChatGptAccounts::set_accounts)
    /// does. It keeps its own settings (usage URL, check interval, file
    /// following, observer).
    ///
    /// # Errors
    ///
    /// Fails as `set_accounts` does when a list set before can't take the
    /// entries, and then nothing changes.
    pub fn set_chatgpt_accounts(
        &self,
        accounts: providers::openai::ChatGptAccounts,
    ) -> Result<(), Error> {
        let mut given = Some(accounts);
        let list = self
            .set_accounts
            .get_or_init(|| given.take().expect("taken once"));
        if let Some(accounts) = given {
            list.set_accounts(accounts.accounts().iter().cloned())?;
        }
        let _replaced = {
            let mut set = self.write_set_clients();
            set.openai_first.get_or_insert(OpenAIRoute::ChatGpt);
            // Taken out under the lock and dropped after it.
            set.openai_login.replace(SetLogin::Accounts)
        };
        Ok(())
    }

    /// Configures the OpenAI provider with the Codex `auth.json` files of
    /// several ChatGPT accounts, labelled, first preferred. See
    /// [`with_chatgpt_accounts`](Self::with_chatgpt_accounts) and
    /// [`ChatGptAccounts::from_codex_auth_files`](providers::openai::ChatGptAccounts::from_codex_auth_files).
    pub fn with_codex_auth_files<'a>(
        self,
        files: impl IntoIterator<Item = (&'a str, &'a crate::codex_auth::CodexAuthFile)>,
    ) -> Result<Self, Error> {
        let accounts = providers::openai::ChatGptAccounts::from_codex_auth_files(files)?;
        Ok(self.with_chatgpt_accounts(accounts))
    }

    /// The ChatGPT account list set with
    /// [`set_chatgpt_accounts`](Self::set_chatgpt_accounts), else the one
    /// installed with [`with_chatgpt_accounts`](Self::with_chatgpt_accounts),
    /// for its statuses, [`check_now`](providers::openai::ChatGptAccounts::check_now),
    /// [`mark_usable`](providers::openai::ChatGptAccounts::mark_usable), and
    /// [`set_accounts`](providers::openai::ChatGptAccounts::set_accounts).
    /// Clones of this `LLMClient` share it.
    pub fn chatgpt_accounts(&self) -> Option<&providers::openai::ChatGptAccounts> {
        self.set_accounts.get().or(self.openai_accounts.as_ref())
    }

    /// Installs a preconfigured OpenAI client (for example one with
    /// [`with_base_url`](providers::openai::OpenAIClient::with_base_url))
    /// in the place of its credentials' route, and makes that route the
    /// default. A ChatGPT login replaces the account list built with.
    pub fn with_openai_client(mut self, client: providers::openai::OpenAIClient) -> Self {
        self.put_openai(client);
        self
    }

    /// Installs a preconfigured Anthropic client.
    pub fn with_anthropic_client(mut self, client: providers::anthropic::AnthropicClient) -> Self {
        self.anthropic_client = Some(self.idle(
            client,
            providers::anthropic::AnthropicClient::with_stream_idle_timeout,
        ));
        self
    }

    /// Installs a preconfigured Google client.
    pub fn with_google_client(mut self, client: providers::google::GoogleClient) -> Self {
        self.google_client = Some(self.idle(
            client,
            providers::google::GoogleClient::with_stream_idle_timeout,
        ));
        self
    }

    /// Sets the OpenAI client of its credentials' route for this `LLMClient`
    /// and every clone of it, made before or after, and makes that route
    /// the default, for an application that takes credentials while it runs.
    /// Models that name no route move to it. Models that name the other
    /// route keep going that way.
    ///
    /// It comes before the client (or the ChatGPT accounts) the client was
    /// built with for that route, and replaces one set before. Requests that
    /// start afterwards use it, also those of conversations and agent runs
    /// already going on. Requests in flight finish with the client they
    /// started with.
    ///
    /// Each clone applies its own OpenAI settings when set, just as
    /// [`with_openai_client`](Self::with_openai_client) does. This covers the
    /// trace, hook, `originator`, `User-Agent`, and stream idle timeout.
    pub fn set_openai_client(&self, client: providers::openai::OpenAIClient) {
        let _replaced = self.set_openai(client, true);
    }

    /// Sets the OpenAI client of its credentials' route as
    /// [`set_openai_client`](Self::set_openai_client) does, and leaves the
    /// default route as it is. Use it to add a route, such as an API key
    /// beside a ChatGPT login, without moving models that name no route. A
    /// client with no default yet takes the first route set this way (see
    /// [`openai_default_route`](Self::openai_default_route)).
    pub fn set_openai_route_client(&self, client: providers::openai::OpenAIClient) {
        let _replaced = self.set_openai(client, false);
    }

    /// Puts `client` in its route's place among the clients set in use, and
    /// makes the route the default when `default`. Returns what it replaced,
    /// so that the caller drops it after the lock.
    fn set_openai(
        &self,
        client: providers::openai::OpenAIClient,
        default: bool,
    ) -> Option<SetLogin> {
        let route = client.route();
        let client = Arc::new(client);
        let mut set = self.write_set_clients();
        if default {
            set.openai_default = Some(route);
        }
        set.openai_first.get_or_insert(route);
        match route {
            OpenAIRoute::ApiKey => set.openai_key.replace(client).map(SetLogin::Client),
            OpenAIRoute::ChatGpt => set.openai_login.replace(SetLogin::Client(client)),
        }
    }

    /// Sets the Anthropic client of this `LLMClient` and of every clone of
    /// it, made before or after, as
    /// [`set_openai_client`](Self::set_openai_client) sets OpenAI's. Each
    /// clone's stream idle timeout applies to it where one is set.
    pub fn set_anthropic_client(&self, client: providers::anthropic::AnthropicClient) {
        // Taken out under the lock and dropped after it.
        let _replaced = self.write_set_clients().anthropic.replace(client);
    }

    /// Sets the Google client of this `LLMClient` and of every clone of it,
    /// made before or after, as [`set_openai_client`](Self::set_openai_client)
    /// sets OpenAI's. Each clone's stream idle timeout applies to it where
    /// one is set.
    pub fn set_google_client(&self, client: providers::google::GoogleClient) {
        let _replaced = self.write_set_clients().google.replace(client);
    }

    /// Sets the OpenRouter client of this `LLMClient` and of every clone of
    /// it, made before or after, as
    /// [`set_openai_client`](Self::set_openai_client) sets OpenAI's. Each
    /// clone's stream idle timeout applies to it where one is set.
    pub fn set_openrouter_client(&self, client: providers::openrouter::OpenRouterClient) {
        let _replaced = self.write_set_clients().openrouter.replace(client);
    }

    fn write_set_clients(&self) -> std::sync::RwLockWriteGuard<'_, SetClients> {
        self.set_clients
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn read_set_clients(&self) -> std::sync::RwLockReadGuard<'_, SetClients> {
        self.set_clients
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The client set for `provider` while the client is in use, with this
    /// client's settings. OpenAI's go by route ([`sender`](Self::sender)).
    fn set_client(&self, provider: &Provider) -> Option<Box<dyn ProviderClient + Send + Sync>> {
        match provider {
            Provider::Anthropic => {
                let client = self.read_set_clients().anthropic.clone()?;
                Some(Box::new(self.idle(
                    client,
                    providers::anthropic::AnthropicClient::with_stream_idle_timeout,
                )))
            }
            Provider::Google => {
                let client = self.read_set_clients().google.clone()?;
                Some(Box::new(self.idle(
                    client,
                    providers::google::GoogleClient::with_stream_idle_timeout,
                )))
            }
            Provider::OpenRouter => {
                let client = self.read_set_clients().openrouter.clone()?;
                Some(Box::new(self.idle(
                    client,
                    providers::openrouter::OpenRouterClient::with_stream_idle_timeout,
                )))
            }
            Provider::OpenAI | Provider::ClaudeCode | Provider::Antigravity => None,
        }
    }

    /// The client built with for `provider`. OpenAI's go by route
    /// ([`openai_sender`](Self::openai_sender)).
    fn get_provider(&self, provider: &Provider) -> Result<&dyn ProviderClient, Error> {
        match provider {
            Provider::OpenAI => Err(Error::MissingApiKey("OpenAI".to_string())),
            Provider::Anthropic => self
                .anthropic_client
                .as_ref()
                .map(|c| c as &dyn ProviderClient)
                .ok_or_else(|| Error::MissingApiKey("Anthropic".to_string())),
            Provider::Google => self
                .google_client
                .as_ref()
                .map(|c| c as &dyn ProviderClient)
                .ok_or_else(|| Error::MissingApiKey("Google".to_string())),
            Provider::OpenRouter => self
                .openrouter_client
                .as_ref()
                .map(|c| c as &dyn ProviderClient)
                .ok_or_else(|| Error::MissingApiKey("OpenRouter".to_string())),
            Provider::Antigravity => Err(Error::ModelNotSupported(
                "Antigravity models run through the Antigravity CLI. Use arko_agents to run them.".into(),
            )),
            Provider::ClaudeCode => Err(Error::ModelNotSupported(
                "Claude Code models run in a Claude Code session (arko_ai::claude_code), which arko_agents drives for an agent. They take no LLMClient requests.".to_string(),
            )),
        }
    }

    /// Request tracing covers the OpenAI provider only. Says so, once per
    /// provider, when a traced client sends to another.
    fn note_untraced(&self, provider: &Provider) {
        if self.request_trace.is_some() && *provider != Provider::OpenAI {
            crate::notice::warn_once(&format!("trace:{provider:?}"), || {
                format!(
                    "arko_ai: request tracing covers OpenAI requests only. {provider:?} requests are not traced."
                )
            });
        }
    }

    pub async fn generate_text(
        &self,
        conversation: &Conversation,
        config: GenerationConfig,
    ) -> Result<GenerationResponse, Error> {
        let config = self.with_session_settings(config);
        let mut response = if conversation.model.provider == Provider::OpenAI {
            match self.openai_sender(&conversation.model)? {
                (route, Sender::Client(client)) => {
                    client
                        .generate_text_by(conversation, &config, Some(route))
                        .await?
                }
                (_, Sender::Accounts(accounts)) => {
                    accounts
                        .generate_text_with(conversation, &config, Some(self.account_settings()))
                        .await?
                }
            }
        } else if let Some(set) = self.set_client(&conversation.model.provider) {
            self.note_untraced(&conversation.model.provider);
            set.generate_text(conversation, &config).await?
        } else {
            let provider = self.get_provider(&conversation.model.provider)?;
            self.note_untraced(&conversation.model.provider);
            provider.generate_text(conversation, &config).await?
        };
        Self::apply_window(&self.chatgpt_windows, &conversation.model, &mut response);
        Ok(response)
    }

    /// Generate a streamed completion from the conversation.
    ///
    /// Returns a boxed stream of StreamEvent results that can be consumed
    /// to get incremental completion chunks (reasoning, text) and the final
    /// complete response.
    pub async fn generate_stream(
        &self,
        conversation: &Conversation,
        config: GenerationConfig,
    ) -> Result<BoxStream<'static, Result<StreamEvent, Error>>, Error> {
        let config = self.with_session_settings(config);
        let stream = if conversation.model.provider == Provider::OpenAI {
            match self.openai_sender(&conversation.model)? {
                (route, Sender::Client(client)) => {
                    client
                        .generate_stream_by(conversation, &config, Some(route))
                        .await?
                }
                (_, Sender::Accounts(accounts)) => {
                    accounts
                        .generate_stream_with(conversation, &config, Some(self.account_settings()))
                        .await?
                }
            }
        } else if let Some(set) = self.set_client(&conversation.model.provider) {
            self.note_untraced(&conversation.model.provider);
            set.generate_stream(conversation, &config).await?
        } else {
            let provider = self.get_provider(&conversation.model.provider)?;
            self.note_untraced(&conversation.model.provider);
            provider.generate_stream(conversation, &config).await?
        };
        if conversation.model.provider != Provider::OpenAI {
            return Ok(stream);
        }
        let windows = self.chatgpt_windows.clone();
        let model = conversation.model.clone();
        Ok(Box::pin(stream.map(move |event| {
            event.map(|event| match event {
                StreamEvent::End(mut response) => {
                    Self::apply_window(&windows, &model, &mut response);
                    StreamEvent::End(response)
                }
                event => event,
            })
        })))
    }
}

/// The Codex `auth.json` (located through `lookup`, as
/// [`CodexAuthFile::default_path`] locates it) when it holds `refresh_token`
/// for `account_id`. Tokens are compared by SHA-256 fingerprint. A missing or
/// unreadable file is no match. Nothing about the tokens is logged.
///
/// [`CodexAuthFile::default_path`]: crate::codex_auth::CodexAuthFile::default_path
fn codex_file_holding(
    refresh_token: &str,
    account_id: &str,
    lookup: &impl Fn(&str) -> Option<String>,
) -> Option<crate::codex_auth::CodexAuthFile> {
    use sha2::{Digest, Sha256};
    let path = crate::codex_auth::CodexAuthFile::default_path_with(|name| {
        lookup(name).map(std::ffi::OsString::from)
    })?;
    if !path.is_file() {
        return None;
    }
    let file = match crate::codex_auth::CodexAuthFile::load(&path) {
        Ok(file) => file,
        Err(error) => {
            log::debug!(
                "arko_ai: not comparing OPENAI_OAUTH_REFRESH_TOKEN with {}: {error}",
                path.display()
            );
            return None;
        }
    };
    let stored = file.credentials().ok()?;
    let fingerprint = |token: &str| Sha256::digest(token.as_bytes());
    let same_token = stored
        .refresh_token
        .as_deref()
        .is_some_and(|stored| fingerprint(stored) == fingerprint(refresh_token));
    (same_token && stored.account_id == account_id).then_some(file)
}

impl Default for LLMClient {
    fn default() -> Self {
        Self::new()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn try_client(vars: &[(&str, &str)]) -> Result<LLMClient, Error> {
        let vars: HashMap<String, String> = vars
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        LLMClient::from_env_with(|name| vars.get(name).cloned())
    }

    fn client(vars: &[(&str, &str)]) -> LLMClient {
        try_client(vars).unwrap()
    }

    /// Whether OpenAI requests go to the ChatGPT backend, which takes no
    /// output limit. The deprecated questions answer for the default route.
    #[tokio::test]
    #[allow(deprecated)]
    async fn the_client_tells_a_chatgpt_login_from_an_api_key() {
        let sol = Model::openai_gpt_6_2_sol();
        assert!(!LLMClient::new().uses_chatgpt_oauth(&sol));
        assert!(!LLMClient::new().openai_uses_chatgpt_oauth().await);
        let api = LLMClient::new().with_openai_api_key("sk-test");
        assert!(!api.uses_chatgpt_oauth(&sol));
        assert!(!api.openai_uses_chatgpt_oauth().await);
        assert!(!api.is_openai_chatgpt_oauth().await);
        let oauth = LLMClient::new().with_openai_chatgpt_oauth("token", None, "account");
        assert!(oauth.uses_chatgpt_oauth(&sol));
        assert!(oauth.openai_uses_chatgpt_oauth().await);
        assert!(oauth.is_openai_chatgpt_oauth().await);
        assert!(!oauth.uses_chatgpt_oauth(&Model::anthropic_claude_opus_5_5()));
    }

    #[tokio::test]
    async fn from_env_configures_the_providers_it_finds() {
        let empty = client(&[]);
        for provider in [
            Provider::OpenAI,
            Provider::Anthropic,
            Provider::Google,
            Provider::OpenRouter,
        ] {
            assert!(!empty.has_provider(&provider));
        }

        let keys = client(&[
            ("OPENAI_API_KEY", "sk-test"),
            ("ANTHROPIC_API_KEY", "ak-test"),
            ("GEMINI_API_KEY", "g-test"),
            ("OPENROUTER_API_KEY", "or-test"),
        ]);
        assert!(keys.has_provider(&Provider::OpenAI));
        assert_eq!(keys.openai_default_route(), Some(OpenAIRoute::ApiKey));
        assert!(!keys.has_openai_route(OpenAIRoute::ChatGpt));
        assert!(keys.has_provider(&Provider::Anthropic));
        assert!(keys.has_provider(&Provider::Google));
        assert!(keys.has_provider(&Provider::OpenRouter));
        assert!(keys.openrouter().is_some());

        let oauth = client(&[
            ("OPENAI_OAUTH_ACCESS_TOKEN", "access"),
            ("OPENAI_OAUTH_ACCOUNT_ID", "account"),
            ("OPENAI_API_KEY", "sk-test"),
            ("ANTHROPIC_API_KEY", "  "),
        ]);
        // The key beside the login, which is the default.
        assert_eq!(oauth.openai_default_route(), Some(OpenAIRoute::ChatGpt));
        assert!(oauth.has_openai_route(OpenAIRoute::ApiKey));
        let credentials = oauth.openai_chatgpt_oauth_credentials().await.unwrap();
        assert_eq!(credentials.account_id, "account");
        assert!(credentials.refresh_token.is_none());
        assert!(
            !oauth.has_provider(&Provider::Anthropic),
            "blank values are ignored"
        );
    }

    /// Part of the OAuth variables is a mistake, not a reason to bill the API
    /// key instead.
    #[test]
    fn a_partial_oauth_configuration_is_an_error() {
        for (set, named) in [
            (
                vec![("OPENAI_OAUTH_ACCESS_TOKEN", "access")],
                "OPENAI_OAUTH_ACCESS_TOKEN is set",
            ),
            (
                vec![("OPENAI_OAUTH_ACCOUNT_ID", "account")],
                "OPENAI_OAUTH_ACCOUNT_ID is set",
            ),
            (
                vec![
                    ("OPENAI_OAUTH_ACCESS_TOKEN", "access"),
                    ("OPENAI_OAUTH_REFRESH_TOKEN", "refresh"),
                ],
                "OPENAI_OAUTH_ACCESS_TOKEN and OPENAI_OAUTH_REFRESH_TOKEN",
            ),
            (
                vec![("OPENAI_OAUTH_REFRESH_TOKEN", "refresh")],
                "OPENAI_OAUTH_REFRESH_TOKEN is set",
            ),
        ] {
            let mut vars = set.clone();
            vars.push(("OPENAI_API_KEY", "sk"));
            let error = try_client(&vars).err().unwrap();
            assert!(matches!(error, Error::AuthenticationFailed(_)), "{error}");
            let message = error.to_string();
            assert!(message.contains(named), "{message}");
            for (_, value) in set {
                assert!(
                    !message.contains(value),
                    "values are never shown: {message}"
                );
            }
        }
        // Blank values count as unset.
        let key = client(&[("OPENAI_OAUTH_ACCESS_TOKEN", " "), ("OPENAI_API_KEY", "sk")]);
        assert!(key.has_provider(&Provider::OpenAI));
    }

    fn write_codex_auth(dir: &std::path::Path, refresh_token: &str, account_id: &str) {
        std::fs::write(
            dir.join("auth.json"),
            serde_json::json!({
                "auth_mode": "chatgpt",
                "tokens": {
                    "access_token": "file-access",
                    "refresh_token": refresh_token,
                    "account_id": account_id,
                }
            })
            .to_string(),
        )
        .unwrap();
    }

    fn openai(client: &LLMClient) -> &providers::openai::OpenAIClient {
        client.openai_login.as_ref().unwrap()
    }

    /// An environment refresh token that is Codex's own is kept in step with
    /// its auth.json, so a rotation can't sign Codex out.
    #[tokio::test]
    async fn an_environment_refresh_token_codex_holds_uses_its_auth_file() {
        let codex_home = tempfile::tempdir().unwrap();
        write_codex_auth(codex_home.path(), "shared-refresh", "account");
        let home = codex_home.path().to_str().unwrap();
        let oauth = |refresh: &str, account: &str| {
            client(&[
                ("CODEX_HOME", home),
                ("OPENAI_OAUTH_ACCESS_TOKEN", "env-access"),
                ("OPENAI_OAUTH_ACCOUNT_ID", account),
                ("OPENAI_OAUTH_REFRESH_TOKEN", refresh),
            ])
        };

        let shared = oauth("shared-refresh", "account");
        assert!(openai(&shared).has_credential_store());
        assert!(!openai(&shared).warns_unsaved_rotation());
        let credentials = shared.openai_chatgpt_oauth_credentials().await.unwrap();
        assert_eq!(credentials.access_token, "file-access");

        // Another token, or the same token for another account, stays in memory
        // only, with a warning at the first rotation.
        for other in [
            oauth("other-refresh", "account"),
            oauth("shared-refresh", "other"),
        ] {
            assert!(!openai(&other).has_credential_store());
            assert!(openai(&other).warns_unsaved_rotation());
            let credentials = other.openai_chatgpt_oauth_credentials().await.unwrap();
            assert_eq!(credentials.access_token, "env-access");
        }

        // Without a refresh token there is nothing to rotate or compare.
        let no_refresh = client(&[
            ("CODEX_HOME", home),
            ("OPENAI_OAUTH_ACCESS_TOKEN", "env-access"),
            ("OPENAI_OAUTH_ACCOUNT_ID", "account"),
        ]);
        assert!(!openai(&no_refresh).has_credential_store());
        assert!(!openai(&no_refresh).warns_unsaved_rotation());

        // A missing or unreadable file is no match, and ~/.codex is found through
        // HOME when CODEX_HOME is unset.
        let empty = tempfile::tempdir().unwrap();
        std::fs::create_dir(empty.path().join(".codex")).unwrap();
        std::fs::write(empty.path().join(".codex").join("auth.json"), "not json").unwrap();
        let unreadable = client(&[
            ("HOME", empty.path().to_str().unwrap()),
            ("OPENAI_OAUTH_ACCESS_TOKEN", "env-access"),
            ("OPENAI_OAUTH_ACCOUNT_ID", "account"),
            ("OPENAI_OAUTH_REFRESH_TOKEN", "shared-refresh"),
        ]);
        assert!(!openai(&unreadable).has_credential_store());
        let home_dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(home_dir.path().join(".codex")).unwrap();
        write_codex_auth(&home_dir.path().join(".codex"), "shared-refresh", "account");
        let found = client(&[
            ("HOME", home_dir.path().to_str().unwrap()),
            ("OPENAI_OAUTH_ACCESS_TOKEN", "env-access"),
            ("OPENAI_OAUTH_ACCOUNT_ID", "account"),
            ("OPENAI_OAUTH_REFRESH_TOKEN", "shared-refresh"),
        ]);
        assert!(openai(&found).has_credential_store());
    }

    /// Only OpenAI requests are traced. A traced request to another provider
    /// says so once per provider.
    #[tokio::test]
    async fn traced_requests_to_other_providers_warn_that_they_are_not_traced() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let dir = tempfile::tempdir().unwrap();
        // A local server that answers every request with a 500, so the
        // requests fail at once.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let failing = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut request = Vec::new();
                    let mut chunk = [0; 8192];
                    while let Ok(n @ 1..) = socket.read(&mut chunk).await {
                        request.extend_from_slice(&chunk[..n]);
                        let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n") else {
                            continue;
                        };
                        let head = String::from_utf8_lossy(&request[..end]).to_ascii_lowercase();
                        let length: usize = head
                            .lines()
                            .find_map(|line| line.strip_prefix("content-length:"))
                            .map_or(0, |value| value.trim().parse().unwrap_or(0));
                        if request.len() >= end + 4 + length {
                            break;
                        }
                    }
                    let _ = socket
                        .write_all(b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
                        .await;
                });
            }
        });
        let untraced = LLMClient::new()
            .with_anthropic_client(
                providers::anthropic::AnthropicClient::new("test").with_base_url(&failing),
            )
            .with_openai_client(
                providers::openai::OpenAIClient::new("test").with_base_url(&failing),
            );
        let mut claude = Conversation::new(Model::anthropic_claude_opus_5_5());
        claude.add_user_message("Hi.");
        let mut gpt = Conversation::new(Model::openai_gpt_6_astra());
        gpt.add_user_message("Hi.");

        assert!(
            untraced
                .generate_text(&claude, GenerationConfig::default())
                .await
                .is_err()
        );
        assert!(!crate::notice::warned("trace:Anthropic"));

        let traced = untraced.with_request_trace(RequestTrace::new(dir.path()));
        assert!(
            traced
                .generate_text(&gpt, GenerationConfig::default())
                .await
                .is_err()
        );
        assert!(!crate::notice::warned("trace:OpenAI"));
        assert!(
            traced
                .generate_stream(&claude, GenerationConfig::default())
                .await
                .is_err()
        );
        assert!(crate::notice::warned("trace:Anthropic"));
    }

    /// A provider client set while the client is in use reaches every clone,
    /// made before or after, from their next request. It adds the provider,
    /// and replaces the one the client was built with and one set before.
    #[tokio::test]
    async fn a_provider_client_set_in_use_reaches_every_clone() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        // A local server that keeps each request's key and answers 500.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let keys = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let seen = keys.clone();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let seen = seen.clone();
                tokio::spawn(async move {
                    let mut request = Vec::new();
                    let mut chunk = [0; 8192];
                    while let Ok(n @ 1..) = socket.read(&mut chunk).await {
                        request.extend_from_slice(&chunk[..n]);
                        let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n") else {
                            continue;
                        };
                        let head = String::from_utf8_lossy(&request[..end]).to_ascii_lowercase();
                        let length: usize = head
                            .lines()
                            .find_map(|line| line.strip_prefix("content-length:"))
                            .map_or(0, |value| value.trim().parse().unwrap_or(0));
                        if request.len() >= end + 4 + length {
                            let key = head
                                .lines()
                                .find_map(|line| {
                                    line.strip_prefix("x-api-key:")
                                        .or_else(|| line.strip_prefix("authorization: bearer"))
                                })
                                .unwrap_or_default();
                            seen.lock().unwrap().push(key.trim().to_string());
                            break;
                        }
                    }
                    let _ = socket
                        .write_all(b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
                        .await;
                });
            }
        });
        let anthropic =
            |key: &str| providers::anthropic::AnthropicClient::new(key).with_base_url(&url);
        let mut claude = Conversation::new(Model::anthropic_claude_opus_5_5());
        claude.add_user_message("Hi.");
        let last_key = || keys.lock().unwrap().last().cloned();

        let client = LLMClient::new();
        let before = Arc::new(client.clone());
        assert!(!before.has_provider(&Provider::Anthropic));
        client.set_anthropic_client(anthropic("first"));
        let after = client.clone().with_openai_api_key("sk-other");
        for clone in [&client, &*before, &after] {
            assert!(clone.has_provider(&Provider::Anthropic));
            assert!(
                clone
                    .generate_text(&claude, GenerationConfig::default())
                    .await
                    .is_err()
            );
            assert_eq!(last_key().as_deref(), Some("first"));
        }
        // It comes before the client built with, and a later one replaces it.
        let built = LLMClient::new().with_anthropic_client(anthropic("built"));
        assert!(
            built
                .generate_stream(&claude, GenerationConfig::default())
                .await
                .is_err()
        );
        assert_eq!(last_key().as_deref(), Some("built"));
        built.set_anthropic_client(anthropic("first"));
        before.set_anthropic_client(anthropic("second"));
        for clone in [&built, &client] {
            assert!(
                clone
                    .generate_stream(&claude, GenerationConfig::default())
                    .await
                    .is_err()
            );
        }
        assert_eq!(
            *keys.lock().unwrap(),
            ["first", "first", "first", "built", "first", "second"]
        );

        // A key set over a ChatGPT login moves the models that name no route,
        // and the OAuth methods still see the login.
        let oauth = client_with_oauth();
        let astra = Model::openai_gpt_6_astra();
        assert!(oauth.uses_chatgpt_oauth(&astra));
        oauth.set_openai_client(providers::openai::OpenAIClient::new("sk-set").with_base_url(&url));
        assert!(!oauth.uses_chatgpt_oauth(&astra));
        assert!(oauth.uses_chatgpt_oauth(&astra.clone().with_openai_route(OpenAIRoute::ChatGpt)));
        assert!(oauth.openai_chatgpt_oauth_credentials().await.is_some());
        let mut gpt = Conversation::new(astra);
        gpt.add_user_message("Hi.");
        assert!(
            oauth
                .generate_text(&gpt, GenerationConfig::default())
                .await
                .is_err()
        );
        assert_eq!(last_key().as_deref(), Some("sk-set"));
    }

    fn client_with_oauth() -> LLMClient {
        client(&[
            ("OPENAI_OAUTH_ACCESS_TOKEN", "access"),
            ("OPENAI_OAUTH_ACCOUNT_ID", "account"),
        ])
    }

    /// The client's OpenAI auth decides whether turning caching off disables
    /// the cache, since the ChatGPT OAuth backend caches regardless. Both
    /// keep GPT-6 Astra's cache for 30 minutes.
    #[tokio::test]
    async fn prompt_cache_lifetime_reads_the_openai_auth() {
        use crate::prompt_cache::{
            CHATGPT_OAUTH_PROMPT_CACHE_LIFETIME, OPENAI_STANDARD_PROMPT_CACHE_LIFETIME,
            PromptCacheLifetime,
        };
        let off = GenerationConfig::default().with_prompt_caching(false);
        let model = Model::openai_gpt_6_astra();
        let key = client(&[("OPENAI_API_KEY", "sk-test")]);
        assert_eq!(
            key.prompt_cache_lifetime(&model, &GenerationConfig::default())
                .await,
            PromptCacheLifetime::Known(OPENAI_STANDARD_PROMPT_CACHE_LIFETIME)
        );
        assert_eq!(
            key.prompt_cache_lifetime(&model, &off).await,
            PromptCacheLifetime::Disabled
        );
        let oauth = client(&[
            ("OPENAI_OAUTH_ACCESS_TOKEN", "access"),
            ("OPENAI_OAUTH_ACCOUNT_ID", "account"),
        ]);
        for config in [&GenerationConfig::default(), &off] {
            assert_eq!(
                oauth.prompt_cache_lifetime(&model, config).await,
                PromptCacheLifetime::Known(CHATGPT_OAUTH_PROMPT_CACHE_LIFETIME)
            );
        }
        // Other providers don't depend on it, nor on being configured.
        assert_eq!(
            oauth
                .prompt_cache_lifetime(&Model::google_gemini_2_5_pro(), &off)
                .await,
            PromptCacheLifetime::Unknown
        );
    }
}
