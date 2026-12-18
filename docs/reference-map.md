# arko_framework reference map

Use these tables to find a public API or configuration option, the Rust file that
defines it, and the guide to its behavior and defaults. Code paths are relative to
the repository root.

- [arko_ai](#arko_ai)
- [arko_agents](#arko_agents)
- [arko_workflows](#arko_workflows)
- [arko_index](#arko_index)
- [Complete workflow example](#complete-workflow-example)

`arko_agents` uses `arko_ai`, and `arko_workflows` uses both. `arko_index` stands alone.
The tables distinguish defaults from the values you get when you deserialize data
with missing fields. The two can differ.

## arko_ai

`arko_ai` supports OpenAI (API key, ChatGPT OAuth, or both at once), Anthropic, Google Gemini, and OpenRouter models. The providers share the same conversation, response, usage, and error types. For text embeddings, use the Voyage client.

See [arko_ai guide](arko_ai-guide.md) ([OpenAI and ChatGPT OAuth](arko_ai-guide.md#openai-responses-replay-prompt-caching-and-chatgpt-oauth), [ChatGPT OAuth credentials](arko_ai-guide.md#chatgpt-oauth-credentials), [OpenRouter](arko_ai-guide.md#openrouter), [Voyage embeddings](arko_ai-guide.md#voyage-embeddings)).

### Map (arko_ai)

The tables use the shortest public path for each item. Most types are re-exported at the crate root (`arko_ai::LLMClient`). Import the rest from their modules (`arko_ai::providers::openai::OpenAIClient`, `arko_ai::model::ModelType`).

**Modules**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `arko_ai::client` | `LLMClient` sends conversations to each provider. | `arko_ai/src/client.rs` | [Providers and credentials](arko_ai-guide.md#providers-and-credentials) |
| `arko_ai::codex_auth` | Reads a Codex `auth.json` and keeps it in sync as ChatGPT OAuth tokens rotate (`CodexAuthFile`, `CodexAuthStore`, `CodexAuthSync`). | `arko_ai/src/codex_auth.rs` | [ChatGPT OAuth credentials](arko_ai-guide.md#chatgpt-oauth-credentials) |
| `arko_ai::config` | `GenerationConfig` and the enums used by its fields. | `arko_ai/src/config.rs` | [GenerationConfig (arko_ai)](#generationconfig-arko_ai) |
| `arko_ai::conversation` | `Conversation` and `OpenAITurnState`. | `arko_ai/src/conversation.rs` | [Conversation (arko_ai)](#conversation-arko_ai) |
| `arko_ai::error` | `Error`, `RetryClass`, and `ErrorKind`. | `arko_ai/src/error.rs` | [Errors and retries](arko_ai-guide.md#errors-and-retries) |
| `arko_ai::input_limit` | Input token limit for a model and authentication method. | `arko_ai/src/input_limit.rs` | [Models](arko_ai-guide.md#models) |
| `arko_ai::message` | `Message`, `Role`, `Content`, `Image`, `ConfigurationUpdate`. | `arko_ai/src/message.rs` | [Conversation (arko_ai)](#conversation-arko_ai) |
| `arko_ai::model` | The model registry (`Model`, `Provider`, `ModelType`, `ModelPricing`). | `arko_ai/src/model.rs` | [Models](arko_ai-guide.md#models) |
| `arko_ai::pricing` | Price variants (`ServiceTier`, `TierPricing`, `ResidencyPricing`, `ScheduledPricing`). | `arko_ai/src/pricing.rs` | [Usage and cost](arko_ai-guide.md#usage-and-cost) |
| `arko_ai::process_tree` | `ProcessTree` runs a command in a process group on Unix or a job object on Windows. Killing or dropping the tree also ends the programs the command started. `ProcessTree::wait` waits for the command to exit, kills the tree, and collects the exit status. `exited` waits without reaping the child, so the system can't reuse its process group ID yet. | `arko_ai/src/process_tree.rs` | [Claude Code](arko_ai-guide.md#claude-code) |
| `arko_ai::prompt_cache` | How long providers keep prompt-cache entries. | `arko_ai/src/prompt_cache.rs` | [Prompt caching (arko_ai)](#prompt-caching-arko_ai) |
| `arko_ai::providers` | The provider clients, `GenerationResponse`, `StreamEvent`, `ProviderClient`, `EmbeddingResponse`, and the shared HTTP client. | `arko_ai/src/providers/mod.rs` | [Providers and credentials](arko_ai-guide.md#providers-and-credentials) |
| `arko_ai::providers::openai` | OpenAI Responses API client for API keys and ChatGPT OAuth. | `arko_ai/src/providers/openai.rs` | [OpenAI Responses](arko_ai-guide.md#openai-responses-replay-prompt-caching-and-chatgpt-oauth) |
| `arko_ai::providers::anthropic` | Anthropic Messages API client. | `arko_ai/src/providers/anthropic.rs` | [GenerationConfig (arko_ai)](#generationconfig-arko_ai) |
| `arko_ai::providers::google` | Gemini client on the Interactions API. | `arko_ai/src/providers/google.rs` | [Generation settings and tool calls](arko_ai-guide.md#generation-settings-and-tool-calls) |
| `arko_ai::providers::openrouter` | OpenRouter Chat Completions client, options, and model catalog. | `arko_ai/src/providers/openrouter.rs` | [OpenRouter](arko_ai-guide.md#openrouter) |
| `arko_ai::providers::voyage` | Voyage embeddings client. | `arko_ai/src/providers/voyage.rs` | [Voyage embeddings](arko_ai-guide.md#voyage-embeddings) |
| `arko_ai::reasoning` | `ReasoningConfig`, the effort and level enums, and `ReasoningArtifact`. | `arko_ai/src/reasoning.rs` | [Reasoning (arko_ai)](#reasoning-arko_ai) |
| `arko_ai::retry` | `BackoffPolicy` and `MAX_SERVER_DELAY_HINT`. | `arko_ai/src/retry.rs` | [Errors and retries](arko_ai-guide.md#errors-and-retries) |
| `arko_ai::stop` | `StopReason`, `Refusal`, `RefusalSource`. | `arko_ai/src/stop.rs` | [Stop reasons and refusals](arko_ai-guide.md#stop-reasons-and-refusals) |
| `arko_ai::tool` | Tool definitions, calls, results, and tool choice. | `arko_ai/src/tool.rs` | [Tool calls (arko_ai)](#tool-calls-arko_ai) |
| `arko_ai::trace` | Opt-in request tracing (`RequestTrace`). | `arko_ai/src/trace.rs` | [Client and credentials (arko_ai)](#client-and-credentials-arko_ai) |
| `arko_ai::usage` | `UsageInfo`, `ModelCallUsage`, `PlanUsage`, `BillingKind`, `ContextEvent`. | `arko_ai/src/usage.rs` | [Usage and cost](arko_ai-guide.md#usage-and-cost) |
| `arko_ai::embedding_client` | `EmbeddingClient`. | `arko_ai/src/embedding_client.rs` | [Embeddings (arko_ai)](#embeddings-arko_ai) |
| `arko_ai::embedding_config` | `EmbeddingConfig` and `VoyageInputType`. | `arko_ai/src/embedding_config.rs` | [Embeddings (arko_ai)](#embeddings-arko_ai) |
| `arko_ai::embedding_model` | Embedding model registry (`EmbeddingModelDetails`). | `arko_ai/src/embedding_model.rs` | [Voyage embeddings](arko_ai-guide.md#voyage-embeddings) |
| `arko_ai::embedding_provider_identifier` | `EmbeddingProviderIdentifier`. | `arko_ai/src/embedding_provider_identifier.rs` | [Voyage embeddings](arko_ai-guide.md#voyage-embeddings) |
| `arko_ai::token_utils` | Local token counting with Hugging Face tokenizers (`TokenCounter`, `count_tokens`). | `arko_ai/src/token_utils.rs` | [Embeddings (arko_ai)](#embeddings-arko_ai) |

**Clients and credentials**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `LLMClient` | Holds one client per provider (Anthropic, Google, OpenRouter), and one per route for OpenAI (an API key and a ChatGPT login). Each conversation goes to the provider for its model, and an OpenAI one by its model's route. Clones share OpenAI credentials. | `arko_ai/src/client.rs` | [Providers and credentials](arko_ai-guide.md#providers-and-credentials) |
| `LLMClient::new`, `impl Default for LLMClient` | Creates a client without configuring providers or reading the environment. | `arko_ai/src/client.rs` | [Client and credentials (arko_ai)](#client-and-credentials-arko_ai) |
| `LLMClient::from_env`, `LLMClient::from_env_with` | Configures every provider whose credentials are in the environment (`from_env_with` reads each variable through a function). | `arko_ai/src/client.rs` | [Client and credentials (arko_ai)](#client-and-credentials-arko_ai) |
| `LLMClient::with_openai_api_key`, `with_anthropic_api_key`, `with_google_api_key`, `with_openrouter_api_key` | Configures one provider with an API key and replaces any previous client for that provider. For OpenAI it replaces the API key route's client only and makes that route the default. | `arko_ai/src/client.rs` | [Providers and credentials](arko_ai-guide.md#providers-and-credentials) |
| `LLMClient::with_openai_chatgpt_oauth`, `with_openai_chatgpt_oauth_rate_limit_retries` | Configures OpenAI with ChatGPT OAuth credentials in memory. Use the second method to enable retries when a token refresh hits a rate limit. The first leaves retries off. | `arko_ai/src/client.rs` | [Client and credentials (arko_ai)](#client-and-credentials-arko_ai) |
| `LLMClient::with_codex_auth_file` | Configures OpenAI with ChatGPT OAuth credentials from a Codex `auth.json` and keeps them in sync with the file. | `arko_ai/src/client.rs` | [ChatGPT OAuth credentials](arko_ai-guide.md#chatgpt-oauth-credentials) |
| `LLMClient::with_chatgpt_accounts`, `with_codex_auth_files`, `chatgpt_accounts` | Configures or returns an ordered list of ChatGPT OAuth accounts. When one hits a usage limit, requests switch to the next available account. | `arko_ai/src/client.rs` | [Several ChatGPT accounts](arko_ai-guide.md#several-chatgpt-accounts) |
| `ChatGptAccounts` (`new`, `from_codex_auth_files`, `with_status_check_interval`, `with_usage_url`, `with_observer`, `accounts`, `active_account`, `statuses`, `check_now`, `mark_usable`, `read_usage`). `ChatGptAccount` (`new`, `from_codex_auth_file`, `label`, `client`) | The account list. Each request goes to the first account the backend has not refused. Refused accounts come back at their reset time, on a usage check, or when marked usable. | `arko_ai/src/providers/openai/accounts.rs` | [Several ChatGPT accounts](arko_ai-guide.md#several-chatgpt-accounts) |
| `ChatGptAccountEvent::{Exhausted, Switched, Usable, AllExhausted, UsingCredits}`, `SwitchReason`, `UsableReason`. `ChatGptAccountStatus` (`drawing_credits`, `using_credits`). `ChatGptUsageStatus` (`from_json`, `usable`). `CHATGPT_USAGE_URL`, `DEFAULT_STATUS_CHECK_INTERVAL` | Account events, individual account states, and reports from the usage endpoint. `Display` formats an event as a notification. | `arko_ai/src/providers/openai/accounts.rs` | [Several ChatGPT accounts](arko_ai-guide.md#several-chatgpt-accounts) |
| `LLMClient::with_openai_auth`, `LLMClient::update_openai_auth` | `with_openai_auth` installs an OpenAI client with the given `OpenAIAuth` on its route. `update_openai_auth` replaces the credentials of the route they belong to for every clone in place, or returns `Error::MissingApiKey` if that route has no client. | `arko_ai/src/client.rs` | [Client and credentials (arko_ai)](#client-and-credentials-arko_ai) |
| `LLMClient::with_openai_client`, `with_anthropic_client`, `with_google_client`, `with_openrouter_client` | Installs a preconfigured provider client. `LLMClient` overrides only the settings you've supplied (OpenAI trace, hook, `originator`, `User-Agent`, and stream idle timeout). | `arko_ai/src/client.rs` | [Providers and credentials](arko_ai-guide.md#providers-and-credentials) |
| `LLMClient::set_openai_client`, `set_anthropic_client`, `set_google_client`, `set_openrouter_client` | Overrides the original provider client for all subsequent requests, including those from existing and future clones. `set_openai_client` sets the client of its credentials' route and makes that route the default. | `arko_ai/src/client.rs` | [Providers and credentials](arko_ai-guide.md#providers-and-credentials) |
| `OpenAIRoute`, `Model::openai_route`, `Model::with_openai_route` | The way an OpenAI model's requests go, an API key or a ChatGPT login. A model that names none takes the client's default route. | `arko_ai/src/model.rs` | [OpenAI routes](arko_ai-guide.md#openai-routes) |
| `LLMClient::has_openai_route`, `openai_default_route`, `with_openai_default_route`, `set_openai_default_route` | Whether a route has credentials, and the default route of models that name none. | `arko_ai/src/client.rs` | [OpenAI routes](arko_ai-guide.md#openai-routes) |
| `LLMClient::set_openai_route_client`, `set_chatgpt_accounts` | Adds or replaces a route's client, or the ChatGPT route's account list, while the client is in use, and leaves the default route. | `arko_ai/src/client.rs` | [OpenAI routes](arko_ai-guide.md#openai-routes) |
| `LLMClient::pin_openai_route`, `uses_chatgpt_oauth` | Fills in a model's route from the default as of now, so a request is sized and sent one way. Tells whether a model's requests go by the ChatGPT route. | `arko_ai/src/client.rs` | [OpenAI routes](arko_ai-guide.md#openai-routes) |
| `LLMClient::with_openai_originator`, `LLMClient::with_openai_user_agent` | Sends an `originator` or `User-Agent` header with every OpenAI request. None by default. | `arko_ai/src/client.rs` | [Client and credentials (arko_ai)](#client-and-credentials-arko_ai) |
| `LLMClient::with_request_trace` | Writes every OpenAI request and response to a `RequestTrace` directory. | `arko_ai/src/client.rs` | [Client and credentials (arko_ai)](#client-and-credentials-arko_ai) |
| `LLMClient::with_openai_request_hook` | Installs an `OpenAIRequestHook` on the OpenAI client. | `arko_ai/src/client.rs` | [Providers and credentials](arko_ai-guide.md#providers-and-credentials) |
| `LLMClient::with_stream_idle_timeout` | Limits how long a streamed response can go without data. Applies to every provider. Off by default. | `arko_ai/src/client.rs` | [Retries and timeouts (arko_ai)](#retries-and-timeouts-arko_ai) |
| `LLMClient::generate_text`, `LLMClient::generate_stream` | Sends a `Conversation` with a `GenerationConfig` to the model's provider. Returns a `GenerationResponse` or a stream of `StreamEvent`s ending with `End`. | `arko_ai/src/client.rs` | [Quick start](arko_ai-guide.md#generating-text) |
| `LLMClient::new_conversation` | `Conversation::new(model)`. | `arko_ai/src/client.rs` | [Conversation (arko_ai)](#conversation-arko_ai) |
| `LLMClient::has_provider`, `LLMClient::openrouter` | `has_provider` checks whether a provider is configured. `openrouter` gives access to the configured `OpenRouterClient` and its catalog. | `arko_ai/src/client.rs` | [Models and the catalog](arko_ai-guide.md#models-and-the-catalog) |
| `LLMClient::openai_chatgpt_oauth_credentials`, `is_openai_token_expired` | Gets the ChatGPT login's current credentials after any pending refresh, or checks whether its access token expires within a margin, whichever route is the default. The expiry check returns `true` if it can't read the expiry. `is_openai_chatgpt_oauth` and `openai_uses_chatgpt_oauth` are deprecated and answer for the default route. | `arko_ai/src/client.rs` | [ChatGPT OAuth credentials](arko_ai-guide.md#chatgpt-oauth-credentials) |
| `LLMClient::refresh_openai_oauth_token`, `refresh_openai_oauth_token_once`, `refresh_openai_oauth_token_if_expiring`, `refresh_openai_oauth_token_if_expiring_for` | Refreshes the ChatGPT login's credentials. Choose an explicit refresh with optional rate-limit retries, a single request, or a refresh only if the access token expires within a margin, for any request or only for a model that goes by the login. | `arko_ai/src/client.rs` | [ChatGPT OAuth credentials](arko_ai-guide.md#chatgpt-oauth-credentials) |
| `LLMClient::prompt_cache_lifetime` | Returns the prompt-cache lifetime for a model and config. For OpenAI this depends on the model's route. | `arko_ai/src/client.rs` | [Prompt caching (arko_ai)](#prompt-caching-arko_ai) |
| `LLMClient::max_input_tokens` | Returns the model's input token limit for its route. On the ChatGPT route this is the model's context window on that backend. | `arko_ai/src/client.rs` | [ChatGPT OAuth (arko_ai)](#chatgpt-oauth-arko_ai) |
| `providers::openai::OpenAIClient`, `::new`, `::new_chatgpt_oauth`, `::with_auth` | The OpenAI client accepts an API key, ChatGPT OAuth credentials, or an `OpenAIAuth`. | `arko_ai/src/providers/openai.rs` | [OpenAI Responses](arko_ai-guide.md#openai-responses-replay-prompt-caching-and-chatgpt-oauth) |
| `OpenAIClient::with_base_url`, `with_oauth_token_url`, `with_stream_idle_timeout` | Sends requests to `{base_url}/responses`. Sends token refreshes to another URL. Sets or clears (`None`) the stream idle timeout. | `arko_ai/src/providers/openai.rs` | [Client and credentials (arko_ai)](#client-and-credentials-arko_ai) |
| `OpenAIClient::with_oauth_rate_limit_retries`, `with_credential_store` | Enables retries when an explicit token refresh hits a rate limit or keeps credentials in sync with a `ChatGptOAuthStore`. | `arko_ai/src/providers/openai.rs` | [Client and credentials (arko_ai)](#client-and-credentials-arko_ai) |
| `OpenAIClient::with_request_trace`, `with_request_hook`, `with_originator`, `with_user_agent` | The client-level forms of the `LLMClient` settings. Each takes an `Option`, so `None` clears it. | `arko_ai/src/providers/openai.rs` | [Client and credentials (arko_ai)](#client-and-credentials-arko_ai) |
| `OpenAIClient::update_auth`, `is_chatgpt_oauth`, `chatgpt_oauth_credentials`, `is_oauth_token_expired`, `refresh_oauth_token`, `refresh_oauth_token_once`, `refresh_oauth_token_if_expiring` | The client-level forms of the `LLMClient` credential methods. | `arko_ai/src/providers/openai.rs` | [ChatGPT OAuth credentials](arko_ai-guide.md#chatgpt-oauth-credentials) |
| `providers::anthropic::AnthropicClient`, `::new`, `::with_base_url`, `::with_stream_idle_timeout` | The Anthropic provider client. Requests go to `{base_url}/v1/messages`. | `arko_ai/src/providers/anthropic.rs` | [Client and credentials (arko_ai)](#client-and-credentials-arko_ai) |
| `providers::google::GoogleClient`, `::new`, `::with_base_url`, `::with_stream_idle_timeout` | The Gemini provider client. Requests go to `{base_url}/interactions`. | `arko_ai/src/providers/google.rs` | [Client and credentials (arko_ai)](#client-and-credentials-arko_ai) |
| `OpenAIAuth` (`ApiKey`, `ChatGptOAuth`) | An OpenAI API key or `ChatGptOAuthCredentials`. | `arko_ai/src/providers/openai.rs` | [Client and credentials (arko_ai)](#client-and-credentials-arko_ai) |
| `ChatGptOAuthCredentials` (`access_token`, `refresh_token`, `account_id`) | ChatGPT OAuth credentials. `Debug` output redacts all three. | `arko_ai/src/providers/openai.rs` | [ChatGPT OAuth credentials](arko_ai-guide.md#chatgpt-oauth-credentials) |
| `OAuthRefreshResult` (`access_token`, `refresh_token`, `id_token`) | The tokens a refresh returned. `Debug` output redacts them. | `arko_ai/src/providers/openai.rs` | [ChatGPT OAuth credentials](arko_ai-guide.md#chatgpt-oauth-credentials) |
| `ChatGptOAuthStore` (`before_refresh`, `save_refreshed`, `refresh_lock`) | Trait for sharing credential storage with other programs. The client rereads the store before each refresh and writes rotated tokens back to it. `refresh_lock` defaults to `None`. | `arko_ai/src/providers/openai/credential_store.rs` | [ChatGPT OAuth credentials](arko_ai-guide.md#chatgpt-oauth-credentials) |
| `CodexAuthFile`, `::default_path`, `::load_default`, `::load`, `::path`, `::credentials` | A Codex `auth.json` with nested `tokens` or top-level token fields. The default path is `$CODEX_HOME/auth.json` or, if unset, `~/.codex/auth.json`. Loading resolves relative paths to absolute paths and exposes the credentials. | `arko_ai/src/codex_auth.rs` | [ChatGPT OAuth credentials](arko_ai-guide.md#chatgpt-oauth-credentials) |
| `CodexAuthFile::openai_client`, `CodexAuthFile::client` | Creates an `OpenAIClient` or an `LLMClient` that holds one. Both use the file's credentials and a `CodexAuthStore` for the file. | `arko_ai/src/codex_auth.rs` | [ChatGPT OAuth credentials](arko_ai-guide.md#chatgpt-oauth-credentials) |
| `CodexAuthFile::persist`, `persist_tokens`, `write_recovery`, `write_recovery_tokens`, `sync` | Persistence backs up the file and replaces it atomically without overwriting newer credentials from another process. Recovery writes a new `auth.json.recovered-<unix seconds>` file. `sync` reconciles the file with a client configured another way. | `arko_ai/src/codex_auth.rs` | [ChatGPT OAuth credentials](arko_ai-guide.md#chatgpt-oauth-credentials) |
| `CodexAuthStore`, `::new`, `::path`, `impl ChatGptOAuthStore for CodexAuthStore` | A `ChatGptOAuthStore` for a Codex `auth.json`. All stores for the same file in one process share a refresh lock. | `arko_ai/src/codex_auth.rs` | [ChatGPT OAuth credentials](arko_ai-guide.md#chatgpt-oauth-credentials) |
| `CodexAuthSync` (`Unchanged`, `Saved`, `Reloaded`) | The result of `CodexAuthFile::persist` and `sync`. | `arko_ai/src/codex_auth.rs` | [ChatGPT OAuth credentials](arko_ai-guide.md#chatgpt-oauth-credentials) |
| `refresh_chatgpt_oauth_token` | Exchanges a refresh token once through the supplied HTTP client with a 60-second timeout. `client_id` and `token_url` default to the Codex CLI's values. Rejects refresh tokens the process knows are spent. | `arko_ai/src/providers/openai.rs` | [ChatGPT OAuth credentials](arko_ai-guide.md#chatgpt-oauth-credentials) |
| `parse_jwt_expiry`, `is_token_expired` | Reads a JWT's `exp` claim or checks whether it expires within a margin. The check returns `true` if it can't read the claim. | `arko_ai/src/providers/openai.rs` | [ChatGPT OAuth credentials](arko_ai-guide.md#chatgpt-oauth-credentials) |
| `http_client`, `http_client_builder` | Returns the providers' HTTP client or its builder. The client uses rustls with the OS trust store, HTTP/1.1, and a 30-second connect timeout. It has no total deadline and doesn't follow redirects. | `arko_ai/src/providers/mod.rs` | [Client and credentials (arko_ai)](#client-and-credentials-arko_ai) |
| `RequestTrace`, `::new`, `::dir` | An opt-in trace directory for OpenAI requests and responses (`calls.jsonl` plus one request and response file per call). | `arko_ai/src/trace.rs` | [Client and credentials (arko_ai)](#client-and-credentials-arko_ai) |
| `OpenAIRequestHook` (`prepare`, `observe_response`) | Trait for adjusting OpenAI request headers and bodies before sending and observing response headers. Both methods do nothing by default. | `arko_ai/src/providers/openai/request_hook.rs` | [Providers and credentials](arko_ai-guide.md#providers-and-credentials) |

**Requests and responses**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `GenerationConfig`, `impl Default` | Per-request settings. Every field defaults to `None`. Omitted fields deserialize to their defaults, so partial JSON or YAML is valid. A setting the model's provider has no use for is dropped with a warning. | `arko_ai/src/config.rs` | [GenerationConfig (arko_ai)](#generationconfig-arko_ai) |
| `GenerationConfig::temperature`, `with_temperature` | Sampling temperature. `None` sends none. | `arko_ai/src/config.rs` | [GenerationConfig (arko_ai)](#generationconfig-arko_ai) |
| `GenerationConfig::new` | Deprecated. Use `GenerationConfig::default().with_temperature(t)`. | `arko_ai/src/config.rs` | [GenerationConfig (arko_ai)](#generationconfig-arko_ai) |
| `GenerationConfig::max_tokens`, `with_max_tokens` | Output-token limit. `None` means the model's own maximum. | `arko_ai/src/config.rs` | [GenerationConfig (arko_ai)](#generationconfig-arko_ai) |
| `GenerationConfig::verbosity`, `with_verbosity`. `Verbosity` (`Low`, `Medium`, `High`) | Output verbosity (OpenAI GPT-5 and GPT-6, OpenRouter). | `arko_ai/src/config.rs` | [GenerationConfig (arko_ai)](#generationconfig-arko_ai) |
| `GenerationConfig::reasoning`, `with_reasoning` | The `ReasoningConfig` for the request. Each provider takes its own variants. | `arko_ai/src/config.rs` | [Reasoning (arko_ai)](#reasoning-arko_ai) |
| `GenerationConfig::openai_reasoning_mode`, `with_openai_reasoning_mode` | OpenAI `reasoning.mode` (`standard`, `pro`) for GPT-5.6 and GPT-6 on API-key requests. GPT-6.3 Astra takes only `standard`. ChatGPT OAuth omits it and warns once. | `arko_ai/src/config.rs` | [GenerationConfig (arko_ai)](#generationconfig-arko_ai) |
| `GenerationConfig::anthropic_thinking_enabled`, `with_anthropic_thinking_enabled` | Turns Anthropic thinking on (adaptive where no reasoning config is given) or off. | `arko_ai/src/config.rs` | [GenerationConfig (arko_ai)](#generationconfig-arko_ai) |
| `GenerationConfig::prompt_caching`, `with_prompt_caching` | Turns prompt caching on or off for the request. `None` inherits `Conversation::enable_cache`. | `arko_ai/src/config.rs` | [Prompt caching (arko_ai)](#prompt-caching-arko_ai) |
| `GenerationConfig::anthropic_summarized_thinking`, `with_anthropic_summarized_thinking` | Requests summarized Claude thinking text on models that omit it by default. | `arko_ai/src/config.rs` | [GenerationConfig (arko_ai)](#generationconfig-arko_ai) |
| `GenerationConfig::long_context`, `with_long_context` | Requests Claude's 1M-token context. Claude 4.6 and later include it by default, so arko sends no flag. | `arko_ai/src/config.rs` | [GenerationConfig (arko_ai)](#generationconfig-arko_ai) |
| `GenerationConfig::tool_config`, `with_tool_config` | Tool definitions, tool choice, and parallel-call setting for the request. | `arko_ai/src/config.rs` | [Tool calls (arko_ai)](#tool-calls-arko_ai) |
| `GenerationConfig::interleaved_thinking`, `with_interleaved_thinking` | Claude interleaved thinking between tool calls. | `arko_ai/src/config.rs` | [GenerationConfig (arko_ai)](#generationconfig-arko_ai) |
| `GenerationConfig::openai_service_tier`, `with_openai_service_tier`. `OpenAIServiceTier` (`Auto`, `Default`, `Flex`, `Fast`), `OpenAIServiceTier::pricing_tier` | OpenAI `service_tier`. `Fast` sends `priority`. ChatGPT OAuth accepts only `Fast` on models where Codex offers it and `Default` (omit the tier). `pricing_tier` returns the `ServiceTier` used for cost. `Auto` and `Default` both cost the `Standard` rate. | `arko_ai/src/config.rs` | [GenerationConfig (arko_ai)](#generationconfig-arko_ai) |
| `GenerationConfig::anthropic_cache_ttl`, `with_anthropic_cache_ttl` | `ttl` of the `cache_control` arko sends for Claude (`AnthropicCacheTtl`). | `arko_ai/src/config.rs` | [Prompt caching (arko_ai)](#prompt-caching-arko_ai) |
| `GenerationConfig::long_prompt_cache`, `with_long_prompt_cache`, `claude_cache_ttl` | Selects the longer of two prompt-cache lifetimes where available (1 hour on Claude, 12 hours on OpenAI GPT-5.6 and later with an API key). `claude_cache_ttl` returns the `ttl` to send based on `anthropic_cache_ttl` or this setting. | `arko_ai/src/config.rs` | [Prompt caching (arko_ai)](#prompt-caching-arko_ai) |
| `GenerationConfig::anthropic_fast_mode`, `with_anthropic_fast_mode` | Enables Anthropic fast mode (`speed: "fast"`) on Fable 5.2, Mythos 5.2, Opus 5.5, Opus 5, and Opus 4.8. | `arko_ai/src/config.rs` | [GenerationConfig (arko_ai)](#generationconfig-arko_ai) |
| `GenerationConfig::anthropic_inference_geo`, `with_anthropic_inference_geo`. `AnthropicInferenceGeo` (`Global`, `Us`) | Anthropic `inference_geo` for Claude 4.6 and later. | `arko_ai/src/config.rs` | [GenerationConfig (arko_ai)](#generationconfig-arko_ai) |
| `GenerationConfig::openrouter`, `with_openrouter_options` | Per-request `OpenRouterOptions`, merged over the client's default options. | `arko_ai/src/config.rs` | [OpenRouter (arko_ai)](#openrouter-arko_ai) |
| `providers::ProviderClient` (`generate_text`, `generate_stream`) | The trait the four provider clients implement. `LLMClient` holds only its own concrete clients, so another implementation can't be plugged into it. | `arko_ai/src/providers/mod.rs` | [Providers and credentials](arko_ai-guide.md#providers-and-credentials) |
| `GenerationResponse` (`message`, `usage`, `model_call_usage`, `stop_reason`, `refusal`, `openai_turn_state`) | The result of a model call includes the assistant message, `UsageInfo`, `ModelCallUsage`, the normalized `StopReason`, any `Refusal`, and the ChatGPT backend's turn-state token. | `arko_ai/src/providers/mod.rs` | [Quick start](arko_ai-guide.md#generating-text) |
| `GenerationResponse::text`, `served_model`, `rerouted` | Returns the concatenated message text, identifies the model that served the call according to the provider, or checks whether that model differs from the one requested. | `arko_ai/src/providers/mod.rs` | [OpenAI Responses](arko_ai-guide.md#openai-responses-replay-prompt-caching-and-chatgpt-oauth) |
| `GenerationResponse::single_tool_call` | Returns the single call to the specified tool in a forced response. Otherwise returns `Error::Refusal`, `Error::UnexpectedToolCalls`, or `Error::InvalidToolArguments`. | `arko_ai/src/providers/mod.rs` | [Generation settings and tool calls](arko_ai-guide.md#generation-settings-and-tool-calls) |
| `StreamEvent` (`ReasoningChunk`, `TextChunk`, `Refusal`, `ToolCallStart { index, name }`, `ToolCallArgumentsDelta { index, delta }`, `End`) | `generate_stream` emits reasoning and text fragments, native tool-call starts, and argument fragments. `End` carries the complete `GenerationResponse`. A refusal appears once just before `End`. | `arko_ai/src/providers/mod.rs` | [Quick start](arko_ai-guide.md#generating-text) |

**Reasoning**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `ReasoningConfig::OpenAI { effort, include_summaries }`, `ReasoningConfig::openai` | OpenAI reasoning effort. `include_summaries: true` sends `reasoning.summary: "auto"`. | `arko_ai/src/reasoning.rs` | [Reasoning (arko_ai)](#reasoning-arko_ai) |
| `ReasoningConfig::Anthropic { budget_tokens, effort }`, `anthropic`, `anthropic_with_effort` | Claude manual thinking budget, with an optional effort. | `arko_ai/src/reasoning.rs` | [Reasoning (arko_ai)](#reasoning-arko_ai) |
| `ReasoningConfig::AnthropicAdaptive { effort }`, `anthropic_adaptive`, `anthropic_adaptive_with_effort` | Claude adaptive thinking (Claude 4.6 and later), with an optional effort. | `arko_ai/src/reasoning.rs` | [Reasoning (arko_ai)](#reasoning-arko_ai) |
| `ReasoningConfig::Gemini { thinking_level, include_summaries }`, `gemini` | Gemini thinking level. | `arko_ai/src/reasoning.rs` | [Reasoning (arko_ai)](#reasoning-arko_ai) |
| `ReasoningConfig::Google { thinking_budget, include_summaries }`, `google` | A Gemini thinking budget, mapped to a thinking level before sending. | `arko_ai/src/reasoning.rs` | [Reasoning (arko_ai)](#reasoning-arko_ai) |
| `ReasoningConfig::OpenRouter(OpenRouterReasoning)`, `openrouter`, `openrouter_effort` | OpenRouter's `reasoning` object. The only variant OpenRouter models take. | `arko_ai/src/reasoning.rs` | [Reasoning (arko_ai)](#reasoning-arko_ai) |
| `ReasoningConfig::to_openrouter` | The closest `OpenRouterReasoning` for another variant. `Error::InvalidRequest` where none exists (a budget with an effort, a negative Google budget other than -1). | `arko_ai/src/reasoning.rs` | [Reasoning](arko_ai-guide.md#reasoning) |
| `ReasoningConfig::is_enabled`, `ReasoningConfig::provider` | `is_enabled` returns false only for a zero Anthropic or Google budget or for OpenRouter with `enabled: false` or effort `none`. `provider` returns the `Provider` that accepts the config. | `arko_ai/src/reasoning.rs` | [Reasoning (arko_ai)](#reasoning-arko_ai) |
| `OpenAIEffort` (`None`, `Minimal`, `Low`, `Medium`, `High`, `XHigh`, `Max`) | OpenAI efforts, validated per model when the request is built. | `arko_ai/src/reasoning.rs` | [Reasoning (arko_ai)](#reasoning-arko_ai) |
| `OpenAIReasoningMode` (`Standard`, `Pro`) | OpenAI reasoning mode (`GenerationConfig::openai_reasoning_mode`, `OpenRouterReasoning::mode`). | `arko_ai/src/reasoning.rs` | [GenerationConfig (arko_ai)](#generationconfig-arko_ai) |
| `AnthropicReasoningEffort` (`Low`, `Medium`, `High`, `XHigh`, `Max`) | Claude efforts, validated per model. | `arko_ai/src/reasoning.rs` | [Reasoning (arko_ai)](#reasoning-arko_ai) |
| `GeminiThinkingLevel` (`Minimal`, `Low`, `Medium`, `High`, `XHigh`), `GeminiThinkingLevel::as_str` | Gemini thinking levels. Saved as `"MINIMAL"` to `"XHIGH"`, sent lowercase. Gemini Helium, Gemini 4 Neon, and Gemini 4 Hydrogen take `XHigh`. Non-exhaustive, so a `match` outside arko_ai needs a `_` arm. `as_str` gives the uppercase form. | `arko_ai/src/reasoning.rs` | [Reasoning (arko_ai)](#reasoning-arko_ai) |
| `ReasoningEffort` (`None`, `Minimal`, `Low`, `Medium`, `High`, `XHigh`, `Max`), `ReasoningEffort::as_str`, `From<OpenAIEffort>`, `From<AnthropicReasoningEffort>`, `From<GeminiThinkingLevel>` | Provider-independent effort used by `OpenRouterReasoning` and mid-conversation effort updates. `as_str` is the wire value. | `arko_ai/src/reasoning.rs` | [Reasoning](arko_ai-guide.md#reasoning) |
| `ReasoningSummary` (`Auto`, `Concise`, `Detailed`), `ReasoningContext` (`Auto`, `AllTurns`, `CurrentTurn`) | OpenRouter `reasoning.summary` and `reasoning.context` values. | `arko_ai/src/reasoning.rs` | [Reasoning](arko_ai-guide.md#reasoning) |
| `OpenRouterReasoning` (`effort`, `max_tokens`, `exclude`, `enabled`, `summary`, `context`, `mode`), `::effort`, `::max_tokens`, `::enabled`, `::disabled`, `with_exclude`, `with_summary`, `with_context`, `with_mode`, `impl Default` | OpenRouter's `reasoning` object. Unset fields are omitted, so the model's defaults apply. `effort` and `max_tokens` are exclusive. | `arko_ai/src/reasoning.rs` | [Reasoning](arko_ai-guide.md#reasoning) |
| `ReasoningArtifact` (`OpenAIEncryptedReasoning { items }`, `OpenAIOutputItems { items }`, `AnthropicReasoning { fragments }`, `GoogleReasoning { fragments }`, `OpenRouter { details }`), `ReasoningArtifact::provider` | An assistant message keeps provider state for replay. This can be OpenAI output items (or older encrypted reasoning items), Claude thinking blocks, Gemini thought signatures, or OpenRouter `reasoning_details`. | `arko_ai/src/reasoning.rs` | [OpenAI Responses](arko_ai-guide.md#openai-responses-replay-prompt-caching-and-chatgpt-oauth) |
| `ReasoningArtifact::new_openai_encrypted`, `new_anthropic_thinking`, `new_anthropic_redacted`, `new_anthropic_mixed`, `new_google_reasoning`, `new_openrouter` | Constructors of the artifact variants. | `arko_ai/src/reasoning.rs` | [Persisted data (arko_ai)](#persisted-data-arko_ai) |
| `reasoning::AnthropicReasoningFragment` (`Thinking { thinking, signature }`, `RedactedThinking { data }`), `reasoning::GoogleReasoningFragment` (`summary`, `signature`), `OpenAIReasoningItem` (`encrypted_content`, `summaries`, `id`) | The parts of Claude, Gemini, and older OpenAI artifacts. | `arko_ai/src/reasoning.rs` | [Persisted data (arko_ai)](#persisted-data-arko_ai) |

**Conversations and messages**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `Conversation` (`model`, `system_message`, `enable_cache`, `prompt_cache_key`, `messages`, `openai_turn_state`) | The model, system message, cache setting, prompt-cache key, message history, and ChatGPT turn state sent with each request. | `arko_ai/src/conversation.rs` | [Conversation (arko_ai)](#conversation-arko_ai) |
| `Conversation::new`, `with_system_message`, `with_cache_disabled`, `with_prompt_cache_key` | Creates a conversation with caching on and a random UUID key. The builders set the system message, disable caching, or set the key. | `arko_ai/src/conversation.rs` | [Conversation (arko_ai)](#conversation-arko_ai) |
| `Conversation::add_user_message`, `add_user_message_with_image`, `add_user_message_with_contents` | Append a user message. One without tool results starts a new turn (and drops the ChatGPT turn-state token). | `arko_ai/src/conversation.rs` | [Conversation (arko_ai)](#conversation-arko_ai) |
| `Conversation::refresh_from(&source)` | Updates a copy of a growing conversation to match `source`. Unlike cloning the entire conversation at each step, this reuses the messages at the start that still match. | `arko_ai/src/conversation.rs` | [Conversation (arko_ai)](#conversation-arko_ai) |
| `Conversation::add_assistant_message`, `add_assistant_message_with_reasoning` | Append an assistant message, optionally with a `ReasoningArtifact`. | `arko_ai/src/conversation.rs` | [Conversation (arko_ai)](#conversation-arko_ai) |
| `Conversation::add_assistant_message_from_response` | Append a response's message (not for classifier and content-filter refusals) and record its turn-state token. | `arko_ai/src/conversation.rs` | [Conversation (arko_ai)](#conversation-arko_ai) |
| `Conversation::add_tool_results`, `add_tool_results_with_text` | Append a user message of tool results, optionally followed by text. | `arko_ai/src/conversation.rs` | [Tool images and Gemini 3.x (arko_ai)](#tool-images-and-gemini-3x-arko_ai) |
| `Conversation::tool_history_as_text`, `into_tool_history_as_text`, `TOOL_HISTORY_NOTE` | For requests without tools, replaces each call with `[Earlier tool call ID: NAME, arguments ARGS]` and omits that turn's reasoning. Each results message becomes one record. A note explains that the tools are gone and the quoted output is data. Each result lists the call ID and tool, quotes the output line by line, and includes any images afterward. With no calls, the conversation is borrowed or returned unchanged. | `arko_ai/src/tool_history.rs` | [Tool calls (arko_ai)](#tool-calls-arko_ai) |
| `Conversation::add_reasoning_effort_update`, `add_configuration_update` | Append a mid-conversation `ConfigurationUpdate` (OpenRouter only, replaces a pending update). | `arko_ai/src/conversation.rs` | [Mid-conversation effort updates](arko_ai-guide.md#mid-conversation-effort-updates) |
| `Conversation::current_openai_turn_state`, `record_openai_turn_state`. `OpenAITurnState` (`token`, `turn_start`, `turn_start_fingerprint`) | Reads or records the ChatGPT `x-codex-turn-state` token echoed during the current turn. `OpenAITurnState` stores the token with the index and SHA-256 of the first message in the turn. | `arko_ai/src/conversation.rs` | [ChatGPT OAuth (arko_ai)](#chatgpt-oauth-arko_ai) |
| `Conversation::last_user_turn`, `rephrase_last_user_turn`, `remove_last_user_turn`, `redact_tool_result` | Finds, rephrases, or removes the last user turn after a refusal. Editing the turn drops later messages. `redact_tool_result` replaces one result's text but keeps its images. Returns `Error::InvalidRequest` if there's nothing to edit. | `arko_ai/src/conversation.rs` | [Stop reasons and refusals](arko_ai-guide.md#stop-reasons-and-refusals) |
| `Message` (`role`, `content`, `reasoning_artifact`, `tool_calls`, `id`, `configuration_update`) | One message of the history. | `arko_ai/src/message.rs` | [Conversation (arko_ai)](#conversation-arko_ai) |
| `Message::new_user`, `new_user_with_image`, `new_user_with_contents`, `new_assistant`, `new_assistant_with_reasoning`, `new_system`, `new_configuration_update` | Message constructors. OpenAI, Anthropic, and Gemini reject a `Role::System` message in `messages`. OpenRouter sends it as a system message. Use `Conversation::system_message`. | `arko_ai/src/message.rs` | [Conversation (arko_ai)](#conversation-arko_ai) |
| `Message::image_count`, `has_images`, `remove_images`, `has_tool_calls`, `is_configuration_update` | Counts and removes images, including those inside tool results (their text stays). | `arko_ai/src/message.rs` | [Tool images](arko_ai-guide.md#tool-images) |
| `image_store::ImageStore` (`save`, `load`), `image_store::with_image_store`, `image_store::sample_hash` | Within `with_image_store(store, f)`, a base64 `Image` serializes as `{"Base64": {"stored": <the store's name for it>, "mime_type": ...}}`. Deserialization loads it from the store, so the host can save each image once across many snapshots. Outside that scope, images serialize inline. Reading a stored name fails with `image '...' is saved outside this JSON, and no image store is set to read it`. `sample_hash` hashes the length and 32 slices of data to find possible matches cheaply. | `arko_ai/src/image_store.rs` | [Persistence](../arko_workflows/INDEX.md#persistence-and-checkpoint-state) |
| `Role` (`User`, `Assistant`, `System`) | Message roles. | `arko_ai/src/message.rs` | [Conversation (arko_ai)](#conversation-arko_ai) |
| `Content` (`Text`, `Image`, `ToolResult`), `Content::as_text`, `as_image`, `as_tool_result` | Message content parts. | `arko_ai/src/message.rs` | [Conversation (arko_ai)](#conversation-arko_ai) |
| `Image` (`Url`, `Base64 { data, mime_type }`), `Image::new_url`, `Image::new_base64`, `Image::from_bytes` | Image input. Anthropic and Gemini accept only `Base64`. The data is an `Arc<str>`, so a cloned message or conversation shares its bytes. | `arko_ai/src/message.rs` | [Tool images and Gemini 3.x (arko_ai)](#tool-images-and-gemini-3x-arko_ai) |
| `Image::dimensions`, `Image::estimated_tokens`, `Model::image_tokens` | `dimensions` reads just the header of an inline PNG, JPEG, GIF, or WebP image. Anthropic counts `⌈w/28⌉ × ⌈h/28⌉` tokens with limits of 2,576 px and 4,784 tokens on Claude 4.7 and later (1,568 px and 1,568 tokens before that). OpenAI counts 32 px patches multiplied by 1.2 or uses 512 px tiles. Google counts 258 tokens per tile. `estimated_tokens` uses the current Claude rule. | `arko_ai/src/message.rs`, `arko_ai/src/image_tokens.rs` | [Request size by section](arko_ai-guide.md#request-size-by-section) |
| `RequestSizes` (`system_prompt`, `tool_definitions`, `user_text`, `assistant_text`, `tool_calls`, `tool_results`, `images`, `image_tokens`), `RequestSizes::{new, of, of_request, of_messages, text_of_messages, add_message, add_message_for, text_bytes, tokens, estimated_tokens}` | Text bytes per request section, image count, and estimated image tokens. `text_of_messages` measures only text and skips image headers. | `arko_ai/src/request_size.rs` | [Request size by section](arko_ai-guide.md#request-size-by-section) |
| `ConfigurationUpdate` (`reasoning_effort`), `ConfigurationUpdate::reasoning_effort` | A reasoning-effort change from a point of the conversation onward. | `arko_ai/src/message.rs` | [Mid-conversation effort updates](arko_ai-guide.md#mid-conversation-effort-updates) |

**Tools**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `ToolDefinition` (`name`, `description`, `parameters`, `strict`), `ToolDefinition::new`, `with_strict` | A tool the model may call, with a JSON Schema for its parameters. Not the same type as arko_agents' `ToolDefinition`. | `arko_ai/src/tool.rs` | [Tool calls (arko_ai)](#tool-calls-arko_ai) |
| `ToolCall` (`id`, `name`, `arguments`, `thought_signature`, `provider_id`, `invalid_arguments`) | A call from the model. If the arguments aren't valid JSON, `invalid_arguments` holds the raw text and `arguments` is `null`. | `arko_ai/src/tool.rs` | [Tool calls (arko_ai)](#tool-calls-arko_ai) |
| `ToolResult` (`call_id`, `name`, `output`, `is_error`, `images`), `ToolResult::new`, `error`, `from_tool_call`, `error_from_tool_call`, `with_images` | The result of a call. `call_id` identifies the call. Results can include images. | `arko_ai/src/tool.rs` | [Tool images and Gemini 3.x (arko_ai)](#tool-images-and-gemini-3x-arko_ai) |
| `ToolResultImage` (`label`, `image`), `ToolResultImage::new` | An image and short label returned with a tool result. | `arko_ai/src/tool.rs` | [Tool images and Gemini 3.x (arko_ai)](#tool-images-and-gemini-3x-arko_ai) |
| `ToolChoice` (`Auto`, `Required`, `Specific`, `None`) | How the model selects tools. | `arko_ai/src/tool.rs` | [Tool calls (arko_ai)](#tool-calls-arko_ai) |
| `ToolConfig` (`tools`, `tool_choice`, `parallel_tool_calls`), `ToolConfig::new`, `with_tool_choice`, `with_parallel_tool_calls` | The tool setup of a request. | `arko_ai/src/tool.rs` | [Tool calls (arko_ai)](#tool-calls-arko_ai) |

**Stop reasons and refusals**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `StopReason` (`EndTurn`, `ToolUse`, `MaxTokens`, `StopSequence`, `Refusal`, `PauseTurn`, `ContextWindowExceeded`, `Other`), `StopReason::is_truncated` | Why generation stopped, normalized across providers. `is_truncated` is true for `MaxTokens` and `ContextWindowExceeded`. | `arko_ai/src/stop.rs` | [Stop reasons and refusals](arko_ai-guide.md#stop-reasons-and-refusals) |
| `RefusalSource` (`SafetyClassifier`, `Model`, `ContentFilter`), `RefusalSource::keeps_turn` | Who refused. Only a `Model` refusal keeps the turn in history. | `arko_ai/src/stop.rs` | [Stop reasons and refusals](arko_ai-guide.md#stop-reasons-and-refusals) |
| `Refusal` (`source`, `category`, `explanation`, `partial_output`, `provider_details`), `Refusal::new`, `impl Display` | A refusal's details. Displayed as "refused by <source> (<category>): <explanation>". | `arko_ai/src/stop.rs` | [Stop reasons and refusals](arko_ai-guide.md#stop-reasons-and-refusals) |

**Models and pricing**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `Provider` (`OpenAI`, `Anthropic`, `Google`, `OpenRouter`, `ClaudeCode`, `Antigravity`), `Provider::as_telemetry_str` | A model's provider. Telemetry uses `openai`, `anthropic`, `gemini`, `openrouter`, `claude_code`, and `antigravity`. | `arko_ai/src/model.rs` | [Models](arko_ai-guide.md#models) |
| `model::ModelType` (`Standard`, `Reasoning`) | Whether a model reasons. On OpenAI it decides whether `temperature` is accepted and `reasoning.encrypted_content` is requested. | `arko_ai/src/model.rs` | [GenerationConfig (arko_ai)](#generationconfig-arko_ai) |
| `Model` (`provider`, `id`, `model_type`, `max_input_tokens`, `max_output_tokens`, `supports_image_input`, `supports_cache`, `pricing`, `openrouter`) | A model's identity, limits, capabilities, and prices. When `max_tokens` is unset, requests to OpenAI (API key), Anthropic, and Gemini send `max_output_tokens`. | `arko_ai/src/model.rs` | [Models](arko_ai-guide.md#models) |
| `Model::list`, `Model::all`, `Model::find`, `Model::get` | `list` returns the registered models for a provider (empty for OpenRouter). `all` and `find` cover OpenAI, Anthropic, and Google. `find` looks up a model by ID. `get` requires a provider and ID and returns `Error::ModelNotSupported` for unknown models or any OpenRouter model. | `arko_ai/src/model.rs` | [Models](arko_ai-guide.md#models) |
| `providers::openai::list_models`, `providers::anthropic::list_models`, `providers::google::list_models` | The same lists as `Model::list` for each provider. | `arko_ai/src/providers/openai.rs`, `anthropic.rs`, `google.rs` | [Models](arko_ai-guide.md#models) |
| `Model::openrouter`, `Model::openrouter_info` | `openrouter` creates a model from a slug without a network call. Limits and prices start at zero. Image input and caching are assumed. `openrouter_info` returns catalog metadata for models from the OpenRouter catalog. | `arko_ai/src/model.rs` | [Models and the catalog](arko_ai-guide.md#models-and-the-catalog) |
| `Provider::ClaudeCode`, `Model::claude_code` | Runs Anthropic models through the installed Claude Code CLI. `Model::claude_code(model)` wraps a registered Anthropic model with the same ID, limits, and list prices. `Model::list(Provider::ClaudeCode)` mirrors the Anthropic registry. `Model::all` and `Model::find` exclude Claude Code. `LLMClient` rejects these models (`Error::ModelNotSupported`). | `arko_ai/src/model.rs` | [Claude Code](arko_ai-guide.md#claude-code) |
| `arko_ai::claude_code` (`ClaudeSession`, `ClaudeOptions`, `SessionStart`, `SystemPrompt`, `BuiltInTools`, `Effort`, `PermissionMode`, `Hook`, `HookCallback`, `HookEvent`, `PermissionHandler`, `PermissionRequest`, `PermissionDecision`, `ToolServer`, `ClaudeTool`, `ToolOutput`, `Message`, `ContentBlock`, `ResultMessage`, `Turn`, `ClaudeError`) | Client for the installed Claude Code CLI's stream-json control protocol. It handles turns, approvals, hooks, in-process MCP tools, settings, and setting sources. Resume from an earlier message with `SessionStart::Resume { at }` or change the system prompt with `ClaudeOptions::system_prompt_snapshot`. `SessionStart::Fork` forks a session under a new ID. The CLI runs in a separate process group (job object on Windows). Calling `close` or dropping the session kills the CLI and the programs it started. | `arko_ai/src/providers/claude_code/` | [Claude Code](arko_ai-guide.md#claude-code) |
| `Model::openai_gpt_6_3_astra`, `openai_gpt_6_2_astra`, `openai_gpt_6_2_sol`, `openai_gpt_6_astra`, `openai_gpt_6_1_sol`, `openai_gpt_6_1_terra`, `openai_gpt_6_sol`, `openai_gpt_6_luna`, `openai_gpt_5_6_sol`, `openai_gpt_5_6_terra`, `openai_gpt_5_6_luna`, `openai_gpt_5_6` | Registered models `gpt-6.3-astra`, `gpt-6.2-astra`, `gpt-6.2-sol`, `gpt-6-astra`, `gpt-6.1-sol`, `gpt-6.1-terra`, `gpt-6-sol`, `gpt-6-luna`, `gpt-5.6-sol`, `gpt-5.6-terra`, `gpt-5.6-luna`, and `gpt-5.6` (an alias of GPT-5.6 Sol with its prices and limits). | `arko_ai/src/model.rs` | [Models](arko_ai-guide.md#models) |
| `Model::openai_gpt_5_5`, `openai_gpt_5_5_pro`, `openai_gpt_5_4`, `openai_gpt_5_4_pro`, `openai_gpt_5_4_mini`, `openai_gpt_5_4_nano`, `openai_gpt_5_3_codex`, `openai_gpt_5_2`, `openai_gpt_5_2_pro`, `openai_gpt_5_1`, `openai_gpt_5`, `openai_gpt_5_pro`, `openai_gpt_5_mini`, `openai_gpt_5_nano` | Registered models `gpt-5.5-2026-04-23`, `gpt-5.5-pro-2026-04-23`, `gpt-5.4-2026-03-05`, `gpt-5.4-pro-2026-03-05`, `gpt-5.4-mini-2026-03-17`, `gpt-5.4-nano-2026-03-17`, `gpt-5.3-codex`, `gpt-5.2`, `gpt-5.2-pro`, `gpt-5.1-2025-11-13`, `gpt-5-2025-08-07`, `gpt-5-pro-2025-10-06`, `gpt-5-mini-2025-08-07`, `gpt-5-nano-2025-08-07`. | `arko_ai/src/model.rs` | [Models](arko_ai-guide.md#models) |
| `Model::openai_o4_mini`, `openai_o3`, `openai_o3_pro`, `openai_gpt_4_1`, `openai_gpt_4_1_mini`, `openai_gpt_4_1_nano` | Registered models `o4-mini-2025-04-16`, `o3-2025-04-16`, `o3-pro-2025-06-10`, `gpt-4.1-2025-04-14`, `gpt-4.1-mini-2025-04-14`, `gpt-4.1-nano-2025-04-14` (the three `gpt-4.1` models are the only `Standard` OpenAI models). | `arko_ai/src/model.rs` | [Models](arko_ai-guide.md#models) |
| `Model::anthropic_claude_fable_5_2`, `anthropic_claude_mythos_5_2`, `anthropic_claude_fable_5_1`, `anthropic_claude_mythos_5_1`, `anthropic_claude_fable_5`, `anthropic_claude_opus_5_5`, `anthropic_claude_opus_5`, `anthropic_claude_opus_4_8`, `anthropic_claude_sonnet_5_5`, `anthropic_claude_sonnet_5`, `anthropic_claude_haiku_5_5`, `anthropic_claude_opus_4_7`, `anthropic_claude_opus_4_6`, `anthropic_claude_sonnet_4_6` | Registered models `claude-fable-5-2`, `claude-mythos-5-2`, `claude-fable-5-1`, `claude-mythos-5-1`, `claude-fable-5`, `claude-opus-5-5`, `claude-opus-5`, `claude-opus-4-8`, `claude-sonnet-5-5`, `claude-sonnet-5`, `claude-haiku-5-5`, `claude-opus-4-7`, `claude-opus-4-6`, `claude-sonnet-4-6` (the "Claude 4.6 and later" set). Anthropic offers Fable 5.1 as Mythos 5.1 to organizations it has verified. Both have the same rules and prices. Haiku 5.5 costs more for prompts over 100,000 tokens. | `arko_ai/src/model.rs` | [Models](arko_ai-guide.md#models) |
| `Model::anthropic_claude_opus_4_5`, `anthropic_claude_opus_4_1`, `anthropic_claude_opus_4`, `anthropic_claude_sonnet_4_5`, `anthropic_claude_sonnet_4`, `anthropic_claude_haiku_4_5`, `anthropic_claude_3_7_sonnet`, `anthropic_claude_3_5_sonnet_20241022`, `anthropic_claude_3_5_sonnet_20240620` | Registered models `claude-opus-4-5-20251101`, `claude-opus-4-1-20250805`, `claude-opus-4-20250514`, `claude-sonnet-4-5-20250929`, `claude-sonnet-4-20250514`, `claude-haiku-4-5-20251001`, `claude-3-7-sonnet-20250219`, `claude-3-5-sonnet-20241022`, `claude-3-5-sonnet-20240620`. | `arko_ai/src/model.rs` | [Models](arko_ai-guide.md#models) |
| `Model::google_gemini_4_carbon`, `google_gemini_4_argon`, `google_gemini_4_neon`, `google_gemini_helium`, `google_gemini_4_hydrogen`, `google_gemini_3_8_flash`, `google_gemini_3_7_flash`, `google_gemini_3_6_flash`, `google_gemini_3_5_flash`, `google_gemini_3_5_flash_lite`, `google_gemini_3_1_pro`, `google_gemini_3_1_pro_customtools`, `google_gemini_3_1_flash_lite_stable`, `google_gemini_3_1_flash_lite`, `google_gemini_3_0_pro`, `google_gemini_3_0_flash` | Registered models `gemini-4-carbon`, `gemini-4-argon`, `gemini-4-neon`, `gemini-helium`, `gemini-4-hydrogen`, `gemini-3.8-flash`, `gemini-3.7-flash`, `gemini-3.6-flash`, `gemini-3.5-flash`, `gemini-3.5-flash-lite`, `gemini-3.1-pro-preview`, `gemini-3.1-pro-preview-customtools`, `gemini-3.1-flash-lite`, `gemini-3.1-flash-lite-preview`, `gemini-3-pro-preview`, `gemini-3-flash-preview`. | `arko_ai/src/model.rs` | [Models](arko_ai-guide.md#models) |
| `Model::google_gemini_2_5_pro`, `google_gemini_2_5_flash`, `google_gemini_2_5_flash_lite`, `google_gemini_2_0_flash` | Registered models `gemini-2.5-pro`, `gemini-2.5-flash`, `gemini-2.5-flash-lite`, `gemini-2.0-flash` (the only Gemini model without thinking or caching). | `arko_ai/src/model.rs` | [Models](arko_ai-guide.md#models) |
| `Model::supports_forced_tool_choice`, `supports_disabling_parallel_tool_calls`, `reports_stop_reason`, `accepts_tool_result_images` | Checks forced tool choice for a given config. OpenAI, Anthropic, and OpenRouter support `parallel_tool_calls: Some(false)`. All providers report stop reasons. OpenAI, Anthropic, Antigravity, and Gemini 3 and later accept images in tool results if the model supports image input. | `arko_ai/src/model.rs` | [Tool calls (arko_ai)](#tool-calls-arko_ai) |
| `Model::image_refusal` | Returns `None` for a supported user image. Otherwise explains why the model can't accept it. Reasons include lack of image input, a URL for Anthropic, Gemini, Claude Code, or Antigravity, and a GIF for Gemini. | `arko_ai/src/model.rs` | [User images](arko_ai-guide.md#user-images) |
| `Model::image_limits`, `Model::sendable_image`, `Model::check_image`, `image_fit::{ImageLimits, PatchLimit, fit_image, MAX_DECODE_BYTES}` | Provider limits cover bytes per image, pixels per side, formats, animation, and total images and image bytes per request. OpenAI allows 30,000 patches of 32 × 32 px. `sendable_image` returns the image unchanged when possible. Otherwise it can rotate, convert (BMP, TIFF, or the first frame of an animation), scale down, and re-encode the image. Lossless images use PNG when small enough. Other output is JPEG. Failure reasons include unreadable formats like HEIC, images too large to decode or shrink enough, and `image_refusal` errors. Decoding uses at most 256 MB and runs off Tokio's worker threads. `check_image` reads only the header. | `arko_ai/src/image_fit.rs` | [Tool images and Gemini 3.x (arko_ai)](#tool-images-and-gemini-3x-arko_ai) |
| `Model::is_openai_gpt_6_3_astra`, `is_openai_gpt_6_2`, `is_openai_gpt_6_astra`, `is_openai_gpt_6_sol_or_luna`, `is_openai_gpt_5_6`, `is_openai_gpt_5_5_pro`, `is_openai_gpt_5_2_pro`, `is_openai_gpt_5_pro`, `supports_openai_prompt_cache_options` | OpenAI model ID checks. `supports_openai_prompt_cache_options` is true for GPT-5.6, GPT-6, GPT-6.2, and GPT-6.3 Astra. | `arko_ai/src/model.rs` | [Prompt caching (arko_ai)](#prompt-caching-arko_ai) |
| `Model::is_mythos_5_2`, `is_fable_or_mythos_5_2`, `is_fable_5_1`, `is_mythos_5_1`, `is_fable_or_mythos_5_1`, `is_fable_5`, `is_opus_5_5`, `is_opus_5`, `is_opus_4_8`, `is_opus_4_7`, `is_opus_4_6`, `is_opus_4_5`, `is_sonnet_5_5`, `is_sonnet_5`, `is_sonnet_4_6`, `is_haiku_5_5` | Claude model-id tests (exact ids). `is_fable_or_mythos_5_2` and `is_fable_or_mythos_5_1` match either id, since every Fable rule applies to Mythos of the same version. | `arko_ai/src/model.rs` | [GenerationConfig (arko_ai)](#generationconfig-arko_ai) |
| `Model::supports_anthropic_adaptive_thinking`, `defaults_anthropic_adaptive_thinking`, `always_uses_anthropic_adaptive_thinking`, `rejects_anthropic_manual_thinking`, `omits_anthropic_sampling_parameters`, `supports_anthropic_summarized_thinking_display`, `supports_anthropic_effort`, `supports_anthropic_xhigh_effort`, `supports_anthropic_max_effort`, `rejects_anthropic_forced_tool_choice`, `supports_anthropic_fast_mode`, `supports_anthropic_inference_geo`, `has_standard_anthropic_1m_context`, `had_retired_anthropic_long_context_beta`, `supports_long_context`, `supports_interleaved_thinking`, `auto_enables_interleaved_thinking` | The Claude capability rules the Anthropic provider (and, for forced tool choice, OpenRouter) checks before sending. | `arko_ai/src/model.rs` | [GenerationConfig (arko_ai)](#generationconfig-arko_ai) |
| `Model::is_gemini_4`, `supports_gemini_xhigh_thinking`, `is_gemini_3_pro`, `is_gemini_3_flash`, `is_gemini_3_1_pro`, `is_gemini_3_1_flash_lite`, `is_gemini_3_5_flash`, `is_gemini_3_5_flash_lite`, `is_gemini_3_6_flash`, `is_gemini_3_7_flash`, `is_gemini_3_8_flash`, `is_gemini_2_5_pro`, `is_gemini_2_5_flash`, `is_gemini_2_5_flash_lite`, `is_gemini_2_5`, `uses_gemini_thinking_levels` | Gemini model-id tests. `uses_gemini_thinking_levels` is true for the Gemini 3.x and Gemini 4 models. | `arko_ai/src/model.rs` | [Reasoning (arko_ai)](#reasoning-arko_ai) |
| `CHATGPT_OAUTH_MAX_INPUT_TOKENS`, `CHATGPT_OAUTH_LONG_MAX_INPUT_TOKENS`, `chatgpt_oauth_max_input_tokens`, `effective_max_input_tokens` | Codex's catalog sets the default ChatGPT OAuth input limit to 500,000 tokens for GPT-6.2 Sol, GPT-6.1 Sol, and GPT-6.1 Terra. Other models default to 272,000. `effective_max_input_tokens` returns the limit for a given authentication method (`None` if unknown). Requests aren't checked against it. | `arko_ai/src/input_limit.rs` | [ChatGPT OAuth (arko_ai)](#chatgpt-oauth-arko_ai) |
| `chatgpt_oauth_window`, `ChatGptWindow`, `ChatGptWindows`, `LLMClient::chatgpt_windows`, `with_chatgpt_windows` | A model's default and maximum ChatGPT OAuth window (Codex's `max_context_window`). Raise the window by model ID. All client clones share the setting, and both `max_input_tokens` and usage reports reflect it. | `arko_ai/src/input_limit.rs` | [Models](arko_ai-guide.md#models) |
| `ModelPricing` (`input_cost_per_million`, `output_cost_per_million`, `cached_input_cost_per_million`, `cache_write_cost_per_million`, `large_input_threshold`, `large_input_cost_per_million`, `large_output_cost_per_million`, `large_cached_input_cost_per_million`, `large_cache_write_cost_per_million`, `reasoning_output_cost_per_million`, `cache_write_1h_cost_per_million`, `large_cache_write_1h_cost_per_million`, `service_tiers`, `residency`, `schedule`), `impl Default` | List prices in USD per million tokens, long-context prices, tier and residency multipliers, and dated price changes. A token class without its own price is billed at the input rate. `reasoning_output_cost_per_million` is unused. | `arko_ai/src/model.rs` | [Usage and cost](arko_ai-guide.md#usage-and-cost) |
| `ModelPricing::at`, `tier_multiplier`, `offers_tier`, `residency_multiplier` | Looks up prices at a given time, the tier multiplier (1.0 for unpriced tiers), tier availability, or the regional multiplier. | `arko_ai/src/pricing.rs` | [Usage and cost](arko_ai-guide.md#usage-and-cost) |
| `ServiceTier` (`Standard`, `Flex`, `Fast`, `Priority`, `Scale`, `Batch`, `Other`), `ServiceTier::from_openai`, `ServiceTier::from_anthropic` | The processing tier used for pricing, normalized from OpenAI `service_tier` and Anthropic `service_tier`/`speed`. | `arko_ai/src/pricing.rs` | [Usage and cost](arko_ai-guide.md#usage-and-cost) |
| `TierPricing` (`tier`, `multiplier`, `applies_to_long_context`), `::new`, `::flex`, `::fast`, `short_context_only` | A tier's price multiplier. `applies_to_long_context` defaults to `true`. | `arko_ai/src/pricing.rs` | [Usage and cost](arko_ai-guide.md#usage-and-cost) |
| `ResidencyPricing` (`region`, `multiplier`), `::new`. `ScheduledPricing` (`effective_from`, `pricing`), `::new`, `effective_from_unix` | A multiplier for a reported region (Anthropic `inference_geo`). Prices from a UTC date (`YYYY-MM-DD`). | `arko_ai/src/pricing.rs` | [Usage and cost](arko_ai-guide.md#usage-and-cost) |

**Prompt caching**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `PromptCacheLifetime` (`Known(Duration)`, `Unknown`, `Disabled`), `PromptCacheLifetime::longest_wait`, `prompt_cache::MIN_CACHE_MARGIN` | How long the prompt cache lasts after its last use. `wait_for_message` and `terminal_control wait` use `longest_wait` to leave a margin of 10% or 30 seconds, whichever is greater. A 5-minute lifetime allows a 270-second wait. Unknown lifetimes and disabled caching use the same wait. | `arko_ai/src/prompt_cache.rs` | [Prompt caching (arko_ai)](#prompt-caching-arko_ai) |
| `prompt_cache::prompt_cache_lifetime` | Returns the lifetime for a model, config, and authentication method. Reads `GenerationConfig::prompt_caching` and `prompt_cache_lifetime_seconds`, not `Conversation::enable_cache`. | `arko_ai/src/prompt_cache.rs` | [Prompt caching (arko_ai)](#prompt-caching-arko_ai) |
| `prompt_cache::ANTHROPIC_PROMPT_CACHE_LIFETIME`, `ANTHROPIC_EXTENDED_PROMPT_CACHE_LIFETIME`, `OPENAI_STANDARD_PROMPT_CACHE_LIFETIME`, `OPENAI_EXTENDED_PROMPT_CACHE_LIFETIME`, `OPENAI_PROMPT_CACHE_LIFETIME`, `CHATGPT_OAUTH_PROMPT_CACHE_LIFETIME` | Anthropic caches prompts for 5 minutes or 1 hour. With an API key, OpenAI GPT-5.6 and later cache them for 30 minutes or 12 hours. For earlier OpenAI models, arko assumes a conservative 5 minutes. ChatGPT OAuth uses 30 minutes. | `arko_ai/src/prompt_cache.rs` | [Prompt caching (arko_ai)](#prompt-caching-arko_ai) |
| `GenerationConfig::prompt_cache_lifetime_seconds`, `GenerationConfig::with_prompt_cache_lifetime` | The host's prompt-cache lifetime, reported in place of the provider's. | `arko_ai/src/config.rs` | [Prompt caching (arko_ai)](#prompt-caching-arko_ai) |
| `AnthropicCacheTtl` (`FiveMinutes` = `"5m"`, `OneHour` = `"1h"`), `AnthropicCacheTtl::duration` | Claude cache lifetimes and their durations. | `arko_ai/src/config.rs`, `arko_ai/src/prompt_cache.rs` | [Prompt caching (arko_ai)](#prompt-caching-arko_ai) |

**Usage and cost**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `UsageInfo` (`input_tokens`, `output_tokens`, `input_cost`, `output_cost`, `cached_tokens`, `cache_read_cost`, `cache_write_tokens`, `cache_write_1h_tokens`, `cache_write_cost`, `reasoning_tokens`, `service_tier`, `inference_geo`, `total_cost`, `reported_cost`, `upstream_cost`, `billing`, `billed_cost`), `impl Default` | Tokens and cost of a call or a sum of calls. `input_tokens` includes cache reads and writes. `output_tokens` includes reasoning tokens. `total_cost` is the list-price estimate. | `arko_ai/src/usage.rs` | [Usage and cost](arko_ai-guide.md#usage-and-cost) |
| `UsageInfo::billed` | Returns `billed_cost` or, for records saved before billing kinds existed, `total_cost`. | `arko_ai/src/usage.rs` | [Usage and cost](arko_ai-guide.md#usage-and-cost) |
| `UsageInfo::new`, `with_cached_tokens`, `with_cache_write_tokens`, `calculate_cost`, `calculate_cost_at`, `with_reported_cost`, `with_billing`, `for_embedding` | Constructs usage records and computes costs. `calculate_cost_at` uses the list prices, tier, and residency in effect at the given time and sets `billed_cost` from `billing`. | `arko_ai/src/usage.rs` | [Usage and cost](arko_ai-guide.md#usage-and-cost) |
| `impl AddAssign for UsageInfo`, `impl Sum for UsageInfo` | Adds calls with saturating counts. Differences in tier or region make the respective field unknown. Differences in `billing` give `Mixed`. `billed_cost` is the sum of `billed()`. | `arko_ai/src/usage.rs` | [Usage and cost](arko_ai-guide.md#usage-and-cost) |
| `BillingKind` (`Metered` (default), `Subscription`, `ProviderReported`, `NotCharged`, `Mixed`) | Determines `billed_cost`. A call can use the estimate, the provider's reported charge, or zero (ChatGPT OAuth or an Anthropic classifier refusal in an unbilled category). Mixed records sum the charges. | `arko_ai/src/usage.rs` | [Usage and cost](arko_ai-guide.md#usage-and-cost) |
| `ModelCallUsage` (`call_id`, `provider`, `model`, `input_tokens`, `output_tokens`, `max_input_tokens`, `context_usage_percent`, `input_delta_from_previous_call`, `stop_reason`, `stop_details`, `requested_model`, `upstream_provider`, `served_model`, `rerouted`, `plan_usage`, `account`, `subagent`) | Per-call telemetry includes the serving model, token counts, percentage of the input limit used, raw stop reason, rerouting details, and plan usage. For multiple ChatGPT accounts it includes the serving account's label. For Claude Code's `Agent` tool it identifies the subagent. | `arko_ai/src/usage.rs` | [OpenAI Responses](arko_ai-guide.md#openai-responses-replay-prompt-caching-and-chatgpt-oauth) |
| `ModelCallUsage::new`, `with_plan_usage`, `served_model_changed`, `with_served_model`, `with_input_delta`, `with_stop_metadata` | Constructors. `served_model_changed` is true when `requested_model` is set (OpenRouter) or `rerouted` (OpenAI). | `arko_ai/src/usage.rs` | [OpenAI Responses](arko_ai-guide.md#openai-responses-replay-prompt-caching-and-chatgpt-oauth) |
| `PlanUsage` (`plan`, `plan_type`, `active_limit`, `primary`, `secondary`, `credits`, `extra_usage`), `PlanUsage::from_codex_headers`, `most_used_window`. `PlanUsageWindow` (`used_percent`, `window_minutes`, `resets_at`, `reset_after_seconds`). `PlanCredits` (`has_credits`, `unlimited`, `balance`, `usable`). `ExtraUsage` (`enabled`, `in_use`, `status`, `disabled_reason`, `resets_at`, `monthly_limit`, `used_credits`, `utilization`, `currency`, `decimal_places`). `SubscriptionPlan::{ChatGpt, ClaudeCode}` (`ALL`, `key`, `label`) | ChatGPT plan usage comes from `x-codex-*` response headers. Claude Code uses the same type. `plan` identifies `chatgpt` or `claude_code` (`None` for older records). `most_used_window` returns the window with the highest percentage used. `ExtraUsage` tracks Claude usage credits. Flags come from `rate_limit_event` and amounts in minor units come from Claude Code's usage data. | `arko_ai/src/usage.rs` | [OpenAI Responses](arko_ai-guide.md#openai-responses-replay-prompt-caching-and-chatgpt-oauth) |
| `ContextEvent` (`call_id`, `event_type`, `char_count`, `byte_count`, `token_count`), `ContextEvent::new`, `for_tool_call`, `for_tool_result`, `for_text`, `with_token_count`. `ContextEventType` (`System`, `UserMessage`, `AssistantMessage`, `AssistantToolCall`, `ToolResult`, `ToolDefinition`, `FileAttachment`) | A per-call record of context sizes. No arko crate creates or reads it. | `arko_ai/src/usage.rs` | — |

**Errors and retries**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `Error::ProviderError { message, status, code, retry_after }` | A provider error response or event. Includes the HTTP status (or the status implied by the error code), code, and delay hint. | `arko_ai/src/error.rs` | [Errors and retries](arko_ai-guide.md#errors-and-retries) |
| `Error::HttpError`, `Error::JsonError`, `Error::IoError` | Transport, JSON, or file I/O failures. Transport errors include connection failures, timeouts, and body errors. File errors apply to Codex `auth.json`. | `arko_ai/src/error.rs` | [Retries and timeouts (arko_ai)](#retries-and-timeouts-arko_ai) |
| `Error::ApiError` | An unexpected provider response (no `choices`, a missing field, a malformed stream event). | `arko_ai/src/error.rs` | [Errors and retries](arko_ai-guide.md#errors-and-retries) |
| `Error::AuthenticationFailed`, `Error::MissingApiKey` | Credential problems (partial `OPENAI_OAUTH_*` variables, an expired OAuth access token without a refresh token, Codex `auth.json` problems, a spent refresh token). A provider that isn't configured. | `arko_ai/src/error.rs` | [Client and credentials (arko_ai)](#client-and-credentials-arko_ai) |
| `Error::InvalidRequest`, `Error::UnsupportedFeature` | The client rejected the request before sending it. Examples include invalid values, images on text-only models, image URLs on Anthropic or Gemini, and mid-conversation updates outside OpenRouter. | `arko_ai/src/error.rs` | [GenerationConfig (arko_ai)](#generationconfig-arko_ai) |
| `Error::ProviderNotSupported`, `Error::ModelNotSupported` | A provider client given another provider's conversation (only when calling a provider client directly). An unknown model id (`Model::get`, an embedding model, an OpenRouter slug missing from a loaded catalog). | `arko_ai/src/error.rs` | [Models](arko_ai-guide.md#models) |
| `Error::Refusal` | A refusal raised as an error (Gemini blocked generation, OpenRouter refusal errors, `single_tool_call` on a refused response). Classed `Permanent`. | `arko_ai/src/error.rs` | [Stop reasons and refusals](arko_ai-guide.md#stop-reasons-and-refusals) |
| `Error::StreamTruncated` | A stream that ended before the provider reported completion, or was cut off by the stream idle timeout. | `arko_ai/src/error.rs` | [Retries and timeouts (arko_ai)](#retries-and-timeouts-arko_ai) |
| `Error::UnexpectedToolCalls { expected, stop_reason, found }`, `Error::InvalidToolArguments { name, raw }` | `GenerationResponse::single_tool_call` found no call, several calls, a call to a different tool, or arguments that weren't valid JSON. | `arko_ai/src/error.rs` | [Generation settings and tool calls](arko_ai-guide.md#generation-settings-and-tool-calls) |
| `Error::TokenizerError`, `TokenLimitExceeded`, `MissingHuggingFaceToken`, `BatchSizeLimitExceeded`, `InvalidDimension` | Embedding errors before sending include failures to load a tokenizer or count tokens, inputs or requests over the token limit, oversized batches, and unsupported dimensions. A tokenizer can also require a token, though no registered model does. | `arko_ai/src/error.rs` | [Embeddings (arko_ai)](#embeddings-arko_ai) |
| `Error::Base64Error` | A `From<base64::DecodeError>` conversion. arko_ai's own code doesn't produce it. | `arko_ai/src/error.rs` | — |
| `Error::retry_class`, `is_retryable`, `is_capacity_error`, `is_usage_limit`, `is_rate_limit`, `retry_after` | Returns the retry class, checks whether an error is retryable or belongs to a specific class, or returns the provider's delay hint. | `arko_ai/src/error.rs` | [Retries and timeouts (arko_ai)](#retries-and-timeouts-arko_ai) |
| `RetryClass` (`Permanent`, `Transient`, `Capacity`, `UsageLimit`), `RetryClass::is_retryable` | Recovery classes. Every class but `Permanent` is retryable. | `arko_ai/src/error.rs` | [Retries and timeouts (arko_ai)](#retries-and-timeouts-arko_ai) |
| `ErrorKind` (`Authentication`, `Permission`, `Billing`, `ContextOverflow`, `RequestTooLarge`, `InvalidRequest`, `NotFound`, `Refusal`, `CyberPolicy`, `Unsupported`, `Unknown`), `ErrorKind::as_str` | The cause of a failure, independent of the retry class. Examples include lost credentials, exhausted credits, and requests over the model's input limit. `as_str` uses snake_case. New names deserialize as `Unknown` in older versions. The enum is `#[non_exhaustive]`. | `arko_ai/src/error.rs` | [Retries and timeouts (arko_ai)](#retries-and-timeouts-arko_ai) |
| `Error::kind` | Classifies an error by checking the code, HTTP status, and documented message phrases in that order. Temporary and unrecognized failures return `Unknown`. | `arko_ai/src/error.rs` | [Error kinds](arko_ai-guide.md#error-kinds) |
| `ErrorKind::from_claude_code(error, api_error_status, terminal_reason, text)` | Classifies a failed Claude Code turn from the assistant message's `error`, the result's `api_error_status` and `terminal_reason`, and the text. The arko_agents Claude Code runtime records the kind and pauses with `NonRetryable` on `Authentication`, `Billing`, and `Permission`. Retrying won't fix those failures. | `arko_ai/src/error.rs` | [Error kinds](arko_ai-guide.md#error-kinds) |
| `BackoffPolicy` (`initial`, `max`, `jitter`), `BackoffPolicy::new`, `delay`, `next_delay`. `retry::random_sample` | Exponential backoff shared by the other crates. `new` enables jitter. `delay` uses `random_sample` for randomness and treats a server hint as a minimum. | `arko_ai/src/retry.rs` | [Retries and timeouts (arko_ai)](#retries-and-timeouts-arko_ai) |
| `retry::MAX_SERVER_DELAY_HINT` | Caps provider delay hints at 30 days. | `arko_ai/src/retry.rs` | [Retries and timeouts (arko_ai)](#retries-and-timeouts-arko_ai) |

**Embeddings**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `EmbeddingClient`, `EmbeddingClient::new`, `impl Default` | The embeddings client (Voyage only). `new` configures no key. | `arko_ai/src/embedding_client.rs` | [Embeddings (arko_ai)](#embeddings-arko_ai) |
| `EmbeddingClient::with_voyage_api_key`, `from_env`, `with_voyage_client` | Configures Voyage with a key, from `VOYAGE_API_KEY` (empty counts as unset), or with a preconfigured `VoyageClient`. | `arko_ai/src/embedding_client.rs` | [Embeddings (arko_ai)](#embeddings-arko_ai) |
| `EmbeddingClient::embed` | Embeds texts after local checks (dimension, token counts, input count). Vectors come back in input order. `Error::MissingApiKey` without a Voyage key. | `arko_ai/src/embedding_client.rs` | [Embeddings (arko_ai)](#embeddings-arko_ai) |
| `EmbeddingClient::token_counter`, `count_tokens`, `get_embedding_cost`, `get_embedding_cost_for_token_count` | Creates a reusable `TokenCounter` for a config, counts tokens in one text, or estimates list-price cost from texts or a token count. No request is sent. | `arko_ai/src/embedding_client.rs` | [Voyage embeddings](arko_ai-guide.md#voyage-embeddings) |
| `EmbeddingConfig` (`provider`, `model_id`, `output_dimensionality`, `voyage_input_type`, `voyage_truncation`, `hf_token`, `tokenizer_revision`), `EmbeddingConfig::new` | An embedding request's model and options. `new` sets every option to `None`. `Debug` output redacts `hf_token`. | `arko_ai/src/embedding_config.rs` | [Embeddings (arko_ai)](#embeddings-arko_ai) |
| `EmbeddingConfig::with_output_dimensionality`, `with_voyage_input_type`, `with_voyage_truncation`, `with_tokenizer_revision`, `with_hf_token` | Sets embedding request options. | `arko_ai/src/embedding_config.rs` | [Embeddings (arko_ai)](#embeddings-arko_ai) |
| `VoyageInputType` (`Query`, `Document`), `VoyageInputType::as_str` | Voyage `input_type` (`"query"`, `"document"`). | `arko_ai/src/embedding_config.rs` | [Embeddings (arko_ai)](#embeddings-arko_ai) |
| `EmbeddingModelDetails` (`provider`, `id`, `api_id`, `max_input_tokens_per_item`, `max_batch_total_tokens`, `max_batch_size`, `tokenizer_id`, `requires_hf_token`, `cost_per_million_input_tokens`, `default_dimensions`, `supported_dimensions`), `EmbeddingModelDetails::get` | An embedding model's limits, tokenizer, and price. `get` returns `Error::ModelNotSupported` for unknown models. | `arko_ai/src/embedding_model.rs` | [Voyage embeddings](arko_ai-guide.md#voyage-embeddings) |
| `EmbeddingModelDetails::voyage_4_large`, `voyage_4`, `voyage_4_lite`, `voyage_code_4`, `voyage_3_5`, `voyage_3_large`, `voyage_3_5_lite`, `voyage_code_3` | Registered models `voyage-4-large`, `voyage-4`, `voyage-4-lite`, `voyage-code-4`, `voyage-3.5`, `voyage-3-large`, `voyage-3.5-lite`, `voyage-code-3`. Each accepts up to 32,000 tokens per input and 1,000 inputs per request. Supported dimensions are 256, 512, 1,024 (default), and 2,048. | `arko_ai/src/embedding_model.rs` | [Voyage embeddings](arko_ai-guide.md#voyage-embeddings) |
| `EmbeddingProviderIdentifier` (`Voyage`) | The embeddings provider (Voyage is the only one). | `arko_ai/src/embedding_provider_identifier.rs` | [Voyage embeddings](arko_ai-guide.md#voyage-embeddings) |
| `providers::EmbeddingResponse` (`embeddings`, `usage`) | Vectors in input order and their `UsageInfo`. | `arko_ai/src/providers/mod.rs` | [Voyage embeddings](arko_ai-guide.md#voyage-embeddings) |
| `providers::EmbeddingProviderTrait` (`embed_texts`), `impl EmbeddingProviderTrait for VoyageClient` | The trait `VoyageClient` implements. `EmbeddingClient` holds only a `VoyageClient`, so another implementation can't be plugged into it. | `arko_ai/src/providers/mod.rs` | [Voyage embeddings](arko_ai-guide.md#voyage-embeddings) |
| `providers::voyage::VoyageClient`, `::new`, `::with_base_url` | The Voyage client. Requests go to `{base_url}/embeddings` (default `https://api.voyageai.com/v1`). | `arko_ai/src/providers/voyage.rs` | [Embeddings (arko_ai)](#embeddings-arko_ai) |
| `TokenCounter`, `TokenCounter::count` | Counts tokens with a loaded tokenizer without padding, truncation, or special tokens. | `arko_ai/src/token_utils.rs` | [Voyage embeddings](arko_ai-guide.md#voyage-embeddings) |
| `count_tokens`, `token_utils::count_tokens_with_revision`, `token_utils::count_tokens_for_text` | Counts tokens with a Hugging Face tokenizer from `main` or a specified revision. The cache is keyed by repository and revision. | `arko_ai/src/token_utils.rs` | [Embeddings (arko_ai)](#embeddings-arko_ai) |

**OpenRouter**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `OpenRouterClient`, `OpenRouterClient::new`, `providers::openrouter::OPENROUTER_BASE_URL` | The OpenRouter client (clones share the loaded catalog). Chat requests go to `{base_url}/chat/completions`, default `https://openrouter.ai/api/v1`. | `arko_ai/src/providers/openrouter.rs` | [OpenRouter](arko_ai-guide.md#openrouter) |
| `OpenRouterClient::with_base_url`, `with_base_url_for`, `with_stream_idle_timeout` | Sets a base URL for the client or per model slug for chat requests (`None` keeps the client's URL). `with_stream_idle_timeout` sets the stream idle timeout or clears it with `None`. | `arko_ai/src/providers/openrouter.rs` | [OpenRouter](arko_ai-guide.md#openrouter) |
| `OpenRouterClient::with_default_options`, `default_options` | Default options for every request. `GenerationConfig::openrouter` overrides them field by field. | `arko_ai/src/providers/openrouter.rs` | [Options](arko_ai-guide.md#options) |
| `OpenRouterClient::with_app_attribution`. `AppAttribution` (`url`, `title`, `categories`, `hidden`), `AppAttribution::new`, `with_title`, `with_categories`, `hidden` | Optional app attribution headers (`HTTP-Referer`, `X-OpenRouter-Title`, `X-OpenRouter-Categories`, `X-OpenRouter-App-Visibility: hidden`). | `arko_ai/src/providers/openrouter.rs`, `openrouter/options.rs` | [OpenRouter (arko_ai)](#openrouter-arko_ai) |
| `OpenRouterClient::fetch_models`, `fetch_user_models`, `set_catalog`, `catalog` | Fetches and saves the public catalog (`GET /models` without a key) or the key's catalog (`GET /models/user`). `set_catalog` installs or clears a catalog. `catalog` returns the loaded catalog. | `arko_ai/src/providers/openrouter.rs` | [Models and the catalog](arko_ai-guide.md#models-and-the-catalog) |
| `OpenRouterClient::model`, `OpenRouterClient::resolve_model` | `model` looks up a slug in the catalog. `resolve_model` falls back to `Model::openrouter(slug)` without a catalog. If a loaded catalog lacks the slug, resolution fails with `Error::ModelNotSupported`. Slugs starting with `@` bypass the check. | `arko_ai/src/providers/openrouter.rs` | [Models and the catalog](arko_ai-guide.md#models-and-the-catalog) |
| `OpenRouterCatalog`, `OpenRouterCatalog::from_json`, `from_models`, `models`, `source`, `fetched_at`, `get`, `contains`. `CatalogSource` (`Public`, `User`, `Supplied`) | A catalog built from a saved `/models` response or a model list. It records the source and fetch time. Looking up a variant or `model@preset/...` returns the base model with the requested slug. | `arko_ai/src/providers/openrouter/catalog.rs` | [Models and the catalog](arko_ai-guide.md#models-and-the-catalog) |
| `OpenRouterModelInfo` (`name`, `canonical_slug`, `alias_target`, `context_length`, `max_completion_tokens`, `input_modalities`, `output_modalities`, `supported_parameters`, `reasoning`, `pricing_known`, `expiration_date`), `supports_parameter`, `accepts_images` | Catalog metadata of a model. An empty `supported_parameters` list counts as accepting every parameter. | `arko_ai/src/providers/openrouter/catalog.rs` | [Models and the catalog](arko_ai-guide.md#models-and-the-catalog) |
| `providers::openrouter::OpenRouterReasoningInfo` (`effort_selectable`, `supported_efforts`, `default_effort`, `default_enabled`, `mandatory`, `supports_max_tokens`) | A catalog model's reasoning controls. | `arko_ai/src/providers/openrouter/catalog.rs` | [Models and the catalog](arko_ai-guide.md#models-and-the-catalog) |
| `OpenRouterOptions` (`provider`, `fallback_models`, `auto_router`, `auto_exacto`, `user`, `service_tier`), `OpenRouterOptions::new`, `with_provider`, `with_fallback_models`, `with_auto_router`, `with_auto_exacto`, `with_user`, `with_service_tier`, `merged_over` | Routing and request options. `merged_over` merges `provider` and `auto_router` field by field. Each other request option replaces the entire default value. Unset fields are omitted. | `arko_ai/src/providers/openrouter/options.rs` | [OpenRouter (arko_ai)](#openrouter-arko_ai) |
| `providers::openrouter::OpenRouterServiceTier` (`Auto`, `Default`, `Flex`, `Priority`, `Scale`) | OpenRouter `service_tier` values. | `arko_ai/src/providers/openrouter/options.rs` | [Options](arko_ai-guide.md#options) |
| `AutoExactoPolicy` (`CacheAware` (default), `AllowAutoExacto`, `DisableAutoExacto`) | What arko does about Auto Exacto on tool requests. | `arko_ai/src/providers/openrouter/options.rs` | [OpenRouter (arko_ai)](#openrouter-arko_ai) |
| `ProviderPreferences` (`order`, `only`, `ignore`, `allow_fallbacks`, `require_parameters`, `data_collection`, `zdr`, `enforce_distillable_text`, `quantizations`, `sort`, `max_price`, `preferred_min_throughput`, `preferred_max_latency`, `options`) | OpenRouter's `provider` routing object. Unset fields are omitted. | `arko_ai/src/providers/openrouter/options.rs` | [Options](arko_ai-guide.md#options) |
| `ProviderPreferences::new`, `pinned`, `zdr_only`, `with_order`, `with_only`, `with_ignore`, `with_allow_fallbacks`, `with_require_parameters`, `with_data_collection`, `with_zdr`, `with_enforce_distillable_text`, `with_quantizations`, `with_sort`, `with_max_price`, `with_preferred_min_throughput`, `with_preferred_max_latency`, `with_provider_options`, `merged_over`, `is_empty` | Builders. `pinned(slug)` sets `only` plus `allow_fallbacks: false`. `zdr_only()` sets `zdr: true`. `merged_over` takes each set field over the base. | `arko_ai/src/providers/openrouter/options.rs` | [Options](arko_ai-guide.md#options) |
| `DataCollection` (`Allow`, `Deny`), `providers::openrouter::Quantization` (`Int4`, `Int8`, `Fp4`, `Mxfp4`, `Nvfp4`, `Fp6`, `Fp8`, `Mxfp8`, `Fp16`, `Bf16`, `Fp32`, `Unknown`), `SortBy` (`Price`, `Throughput`, `Latency`, `Exacto`), `providers::openrouter::SortPartition` (`Model`, `None`), `providers::openrouter::ProviderSort` (`By`, `Config { by, partition }`), `ProviderSort::by`, `From<SortBy> for ProviderSort` | Values of the `provider` fields. | `arko_ai/src/providers/openrouter/options.rs` | [Options](arko_ai-guide.md#options) |
| `providers::openrouter::MaxPrice` (`prompt`, `completion`, `request`, `image`, `audio`), `MaxPrice::per_million_tokens`. `providers::openrouter::PerformanceThreshold` (`P50`, `Percentiles { p50, p75, p90, p99 }`) | `provider.max_price` (sent as JSON numbers) and throughput or latency thresholds. | `arko_ai/src/providers/openrouter/options.rs` | [Options](arko_ai-guide.md#options) |
| `AutoRouterOptions` (`allowed_models`, `excluded_models`, `cost_tier`, `provider`), `AutoRouterOptions::new`, `zdr`, `with_allowed_models`, `with_excluded_models`, `with_cost_tier`, `with_provider`, `merged_over`. `AutoRouterCostTier` (`Low`, `Medium`, `High`, `XHigh`, `Max`) | Auto Router settings apply only to `openrouter/auto` and `openrouter/auto-beta`. | `arko_ai/src/providers/openrouter/options.rs` | [OpenRouter (arko_ai)](#openrouter-arko_ai) |

**Example binaries**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `llm_client_cli` `text`, `chat`, `models` | Generates one reply (optionally streamed or with an image), starts a streaming chat, or lists registered models and their CLI aliases. | `arko_ai/examples/llm_client_cli.rs` | [Example binaries (arko_ai)](#example-binaries-arko_ai) |
| `llm_client_cli` `-m`, `--model`. `-s`, `--system`. `-t`, `--temperature`. `-n`, `--max-tokens`. `--long-context` | The model (registered id, alias, or OpenRouter slug) and generation settings. | `arko_ai/examples/llm_client_cli.rs` | [Example binaries (arko_ai)](#example-binaries-arko_ai) |
| `llm_client_cli` `-r`, `--reasoning`. `--reasoning-level`. `--reasoning-effort`. `--reasoning-mode` | Reasoning at the model's defaults or with an explicit effort, level, budget, or mode. | `arko_ai/examples/llm_client_cli.rs` | [Example binaries (arko_ai)](#example-binaries-arko_ai) |
| `llm_client_cli` `text -p`, `--prompt`. `text -i`, `--image PATH`. `text --stream` | The prompt, an image file, and streaming for `text`. | `arko_ai/examples/llm_client_cli.rs` | [Example binaries (arko_ai)](#example-binaries-arko_ai) |
| `llm_client_cli` `--codex-auth`, `--codex-auth-json PATH` | OpenAI ChatGPT OAuth credentials from a Codex `auth.json` instead of the environment. | `arko_ai/examples/llm_client_cli.rs` | [Example binaries (arko_ai)](#example-binaries-arko_ai) |
| `embeddings_demo` | Embeds two texts with `voyage-4-lite` at 256 dimensions. Takes no flags. | `arko_ai/examples/embeddings_demo.rs` | [Example binaries (arko_ai)](#example-binaries-arko_ai) |
| `oauth_cache_probe` `--out`, `--auth-file`, `--conversations`, `--turns`, `--idle-gap`, `--model`, `--effort`, `--label`, `--summarize-only` | Measures ChatGPT OAuth prompt-cache hits with a traced tool-loop workload. | `arko_ai/examples/oauth_cache_probe.rs` | [Example binaries (arko_ai)](#example-binaries-arko_ai) |
| `oauth_cache_probe` `--legacy`, `--session-id-header`, `--thread-id-header`, `--client-request-id-header`, `--echo-turn-state`, `--no-legacy-beta-header`, `--replay-output-items`, `--reasoning-context` | Compares the legacy request format with the Codex format. Enable individual changes to measure their effects on caching. | `arko_ai/examples/oauth_cache_probe.rs` | [Example binaries (arko_ai)](#example-binaries-arko_ai) |

### Client and credentials (arko_ai)

| Setting | Default | Notes |
|---|---|---|
| `LLMClient::new()` | No provider | A request to a provider without a client fails with `Error::MissingApiKey`. The client reads no environment variables unless `from_env` is called. |
| `LLMClient::from_env()` | — | OpenAI uses `OPENAI_OAUTH_ACCESS_TOKEN` and `OPENAI_OAUTH_ACCOUNT_ID` with an optional `OPENAI_OAUTH_REFRESH_TOKEN`. It also loads `OPENAI_API_KEY`. With both routes, the login is the default. Incomplete OAuth credentials return `Error::AuthenticationFailed` without falling back to the key. Other providers use `ANTHROPIC_API_KEY`, `GOOGLE_API_KEY` (or `GEMINI_API_KEY`), and `OPENROUTER_API_KEY`. Blank values count as unset. `from_env_with(lookup)` reads through a function instead. |
| Refresh token from the environment | Kept in memory | The client compares the token's SHA-256 with the token for the same account in Codex's `auth.json` (`$CODEX_HOME/auth.json` or `~/.codex/auth.json`). On a match it uses the file as a credential store, as `with_codex_auth_file` does. Otherwise the first rotation logs a warning once per process because the environment's token stops working after use. |
| `with_openai_chatgpt_oauth(access, refresh, account)` | In memory only | Rotated tokens are not saved and no warning is logged. Save them from `openai_chatgpt_oauth_credentials()`. `with_openai_auth(OpenAIAuth::ChatGptOAuth(..))` behaves the same. |
| `with_codex_auth_file(&file)`, `CodexAuthFile::client()` | — | Before each refresh the client rereads `auth.json` and adopts tokens refreshed by another program for the same account only. It saves rotated tokens immediately. See [ChatGPT OAuth credentials](arko_ai-guide.md#chatgpt-oauth-credentials). |
| `with_chatgpt_accounts(ChatGptAccounts)` | Off (one account) | The first account has priority. Only a backend refusal (`usage_limit_reached` or an `ErrorKind::Billing` code like `credit_balance_exhausted`) takes it out of service. Accounts using credits stay available. A refused request goes to the next account immediately. If all accounts refuse, the request fails with `usage_limit_reached` and the earliest known reset. Requests check the usage endpoint for higher-priority accounts at most once every 5 minutes (`with_status_check_interval`). Checks don't run in the background. Only the serving account's encrypted reasoning and turn-state token are replayed. See [Several ChatGPT accounts](arko_ai-guide.md#several-chatgpt-accounts). |
| Credentials without a refresh token | — | The client uses the access token until the server returns HTTP 401 `token_expired`. That fails with `Error::AuthenticationFailed`. Other 401s return `Error::ProviderError` with status 401. `refresh_openai_oauth_token_if_expiring` returns `None` for credentials without a refresh token. |
| Token-refresh rate-limit retries | Off | Enable with `with_openai_chatgpt_oauth_rate_limit_retries(.., true)` or `OpenAIClient::with_oauth_rate_limit_retries(true)`. An explicit `refresh_openai_oauth_token()` retries HTTP 429 up to 8 times. Waits double from 30 s to 15 min with jitter. A server hint sets a minimum up to 15 min. Refreshes after a 401, `refresh_openai_oauth_token_once`, `refresh_openai_oauth_token_if_expiring`, and `refresh_openai_oauth_token_if_expiring_for` never wait. The arko_agents runtime uses the last method, so this setting has no effect on a client that only runs agents. |
| `with_openai_originator`, `with_openai_user_agent` | Not sent | No `originator` or `User-Agent` header by default. The shared HTTP client sets no `User-Agent`. Token-refresh requests never carry them. |
| `with_request_trace(RequestTrace::new(dir))` | Off | Writes every OpenAI model request and response (full prompts, credential headers redacted, `x-codex-turn-state` hashed) with default file permissions. Token refreshes and other providers are not traced. The first request to each other provider logs a warning. |
| `with_openai_request_hook(hook)` | None | `prepare` can change the headers (the `Authorization` header included) and body of each attempt before sending. `observe_response` gets every response's headers, never its body. |
| `OpenAIClient::with_credential_store(Some(store))`, `with_oauth_token_url(url)` | No store. `https://auth.openai.com/oauth/token` | A `ChatGptOAuthStore` keeps rotated tokens in step with other storage (`CodexAuthStore` for a Codex `auth.json`). `LLMClient::with_openai_auth(OpenAIAuth)` installs either kind of credentials, without a store. |
| `with_stream_idle_timeout(duration)` | Off | Overrides the stream idle timeout for all provider clients, including ones installed later. You can't clear it on `LLMClient`. Individual provider setters accept `None`. See [Retries and timeouts (arko_ai)](#retries-and-timeouts-arko_ai). |
| Provider clients | `https://api.openai.com/v1` (API key), `https://chatgpt.com/backend-api/codex` (ChatGPT OAuth), `https://api.anthropic.com`, `https://generativelanguage.googleapis.com/v1`, `https://openrouter.ai/api/v1`, `https://api.voyageai.com/v1` | Requests go to `/responses` (OpenAI Responses API), `/v1/messages` (Anthropic, `anthropic-version: 2023-06-01`, no beta header by default), `/interactions` (Gemini Interactions API, `?alt=sse` when streaming), `/chat/completions` (OpenRouter Chat Completions API), and `/embeddings` (Voyage). Each client accepts `with_base_url` (one base for both OpenAI auth kinds). Install them with `with_openai_client` and its siblings. |

The HTTP client uses HTTP/1.1, rustls with the operating system's trust store, and
proxy settings from the system and environment (`HTTPS_PROXY` and similar variables).
Connecting times out after 30 seconds. There's no total request deadline. TCP
keep-alives run every 30 seconds. The pool closes connections after 90 seconds of
inactivity. Redirects (3xx) fail so credentials can't reach another host. These
settings are fixed.

### GenerationConfig (arko_ai)

Every field defaults to `None`, including fields omitted from JSON or YAML. You can
use one config across providers. Each provider drops settings it doesn't use and
warns once per process per setting. An invalid value for a supported setting fails
before the request is sent.

Gemini rejects `temperature` and `parallel_tool_calls: Some(false)` with
`Error::UnsupportedFeature` but silently ignores `ToolDefinition::strict`. ChatGPT
OAuth returns `Error::UnsupportedFeature` for Flex and Auto in `openai_service_tier`.
Claude on OpenRouter accepts `anthropic_summarized_thinking` and `long_context`
without sending either.

| Field | `None` means | Allowed values and notes |
|---|---|---|
| `temperature` | Not sent, the model's default | `Error::InvalidRequest` on OpenAI reasoning models (every registered OpenAI model except the `gpt-4.1` ones). `Error::UnsupportedFeature` on Gemini. Dropped with a warning (once per model) on Claude models that take no sampling parameters (Fable 5.x, Mythos 5.x, Opus 5.5, Opus 5, Opus 4.8, Opus 4.7, Sonnet 5.5, Sonnet 5, Haiku 5.5). Other Claude models accept only 1.0 while thinking. Sent to OpenRouter as given. `GenerationConfig::new(t)` is deprecated for `default().with_temperature(t)`. |
| `max_tokens` | OpenAI with an API key, Anthropic, and Gemini send the registered output limit. OpenRouter and ChatGPT OAuth omit it | The client sends an explicit value without checking it against the model's limit. ChatGPT OAuth always omits it because the backend rejects it. Setting it logs a warning once on that route. On Claude through OpenRouter it must exceed a `reasoning.max_tokens` budget. |
| `verbosity` | Not sent | `low`, `medium`, or `high`. OpenAI accepts this on GPT-5.x and GPT-6 by model ID with either authentication method. Other OpenAI models return `Error::InvalidRequest`. OpenRouter sends the value but rejects it with `reasoning.effort` on Claude (`Error::InvalidRequest`). Anthropic and Gemini drop it with a warning. |
| `reasoning` | The model's default. See [Reasoning (arko_ai)](#reasoning-arko_ai) | Each provider takes its own `ReasoningConfig` variants. Another provider's variant is dropped with a warning. |
| `openai_reasoning_mode` | Not sent | `standard`, `pro`, sent as `reasoning.mode` to GPT-5.6 and GPT-6 on API-key requests. ChatGPT OAuth omits it and warns once. `Error::InvalidRequest` on other OpenAI models, and for `pro` on GPT-6.3 Astra. Dropped with a warning elsewhere (on OpenRouter, set `OpenRouterReasoning::mode`). |
| `anthropic_thinking_enabled` | The model's default | `Some(true)` without an Anthropic reasoning config sends adaptive thinking (`Error::InvalidRequest` before Claude 4.6). `Some(false)` sends `thinking.type: "disabled"`. Fable 5.x, Mythos 5.x, Opus 5.5, and Sonnet 5.5 reject it with `Error::InvalidRequest`. Arko doesn't send Sonnet 5.5's `between_tools`. Disabling thinking also fails with `Error::InvalidRequest` alongside an Anthropic reasoning config or `anthropic_summarized_thinking: Some(true)`. Opus 5 and Haiku 5.5 allow it at `high` effort or below. Without a reasoning config the default effort applies. Other providers, including OpenRouter, drop the setting with a warning. |
| `prompt_caching` | `Conversation::enable_cache` (default `true`) | See [Prompt caching (arko_ai)](#prompt-caching-arko_ai). |
| `anthropic_summarized_thinking` | The model's default display | `Some(true)` sends `thinking.display: "summarized"` on models that omit thinking text by default (Fable 5.x, Mythos 5.x, Opus 5.5, Opus 5, Opus 4.8, Opus 4.7, Sonnet 5.5, Sonnet 5, Haiku 5.5), nothing on others. `Error::InvalidRequest` without active thinking. On a model that thinks adaptively by default, `Some(true)` makes arko send the adaptive `thinking` object explicitly. `Some(false)` sends nothing. |
| `long_context` | Nothing sent | Claude 4.6 and later accept `Some(true)` but already have 1M context. Nothing extra is sent. Prices stay the same, including Haiku 5.5's higher rates for prompts over 100,000 tokens. Other Claude models, including Sonnet 4 and 4.5, return `Error::InvalidRequest`. `Some(false)` sends nothing. |
| `tool_config` | No tools | See [Tool calls (arko_ai)](#tool-calls-arko_ai). |
| `interleaved_thinking` | Automatic on Claude 4.6 and later while adaptive thinking is active | On Anthropic, `Some(true)` requires model support and active thinking. A manual budget on Opus 4.6 doesn't qualify. A manual budget sends the `interleaved-thinking-2025-05-14` beta header. Adaptive thinking needs no header. `Some(false)` returns `Error::InvalidRequest` during adaptive thinking on Claude 4.6 and later. Otherwise it sends nothing. For Claude on OpenRouter, `Some(true)` adds the beta header and `Some(false)` returns `Error::UnsupportedFeature`. |
| `openai_service_tier` | Project default (not sent) | `auto`, `default`, `flex`, or `priority` (`Fast`). With an API key, Flex and Fast require model support (`Error::InvalidRequest` otherwise). ChatGPT OAuth accepts Fast on GPT-6.3 Astra, GPT-6.2 Sol and Astra, GPT-6.1 Sol and Terra, GPT-6 Astra, Sol, and Luna, GPT-5.6 Sol, Terra, and Luna, and GPT-5.5. Other models return `Error::InvalidRequest`. Fast sends `priority` and adds `tier=priority` to `x-codex-routing-hint`. `Default` sends no tier. Flex and Auto return `Error::UnsupportedFeature`. |
| `anthropic_cache_ttl` | No `ttl`, 5 minutes | `"5m"`, `"1h"` (1-hour cache writes cost 2x base input). `Error::InvalidRequest` while caching is off. Also used for Claude on OpenRouter and in Claude Code. Takes precedence over `long_prompt_cache`. |
| `long_prompt_cache` | Each provider's default | `Some(true)` sends `ttl: "1h"` for Claude (Anthropic, OpenRouter, Claude Code's `promptCacheTtl`) and `prompt_cache_options.ttl: "12h"` to OpenAI GPT-5.6 and later with an API key (writes cost 2.5x input, against 1.25x for the default 30 minutes). `Some(false)` sends `"5m"` for Claude and nothing to OpenAI. Ignored with caching off and on routes with one lifetime (OpenAI before GPT-5.6, ChatGPT OAuth, Gemini, other OpenRouter models). |
| `prompt_cache_lifetime_seconds` | Provider's lifetime | Overrides the `Known` or `Unknown` lifetime reported by `prompt_cache_lifetime` without sending anything. Uncached requests and a value of `0` report `Disabled`. Saved configs omit `None`. |
| `anthropic_fast_mode` | Nothing sent | `Some(true)` sends `speed: "fast"` on Fable 5.2, Mythos 5.2, Opus 5.5, Opus 5, and Opus 4.8. It adds the `fast-mode-2026-02-01` beta header on Opus 5 and Opus 4.8 (`Error::InvalidRequest` on other models). Billed at fast-mode rates. |
| `anthropic_inference_geo` | Not sent, the workspace's default | `global`, `us` (1.1x price). Claude 4.6 and later (`Error::InvalidRequest` on older models). |
| `openrouter` | The client's default options | `OpenRouterOptions`, merged over `OpenRouterClient::with_default_options`. See [OpenRouter (arko_ai)](#openrouter-arko_ai). |

### Reasoning (arko_ai)

What is sent without `GenerationConfig::reasoning`:

| Provider | Sent |
|---|---|
| OpenAI, API key | No effort is sent. GPT-5.1, GPT-5.2, and GPT-5.4 default to no reasoning. GPT-5.6 reasoning models get `reasoning.context: "all_turns"`. GPT-6 gets no `reasoning` object. |
| OpenAI, ChatGPT OAuth | `effort: "medium"` on GPT-5.x and GPT-6 models. `context: "all_turns"` on GPT-5.6 and GPT-6. |
| Anthropic | Nothing is sent. Fable 5.x, Mythos 5.x, Opus 5.5, Opus 5, Sonnet 5.5, Sonnet 5, and Haiku 5.5 default to adaptive thinking. Fable 5.x, Mythos 5.x, Opus 5.5, and Sonnet 5.5 require it. Earlier models don't think. |
| Gemini | No `thinking_level` or `thinking_summaries`. The model uses its default level without thought summaries. Gemini 4 Carbon and Argon and 3.5 to 3.8 Flash default to medium. Gemini Helium, 4 Neon and Hydrogen, 3 Pro, 3 Flash, and 3.1 Pro default to high. Both 3.1 and 3.5 Flash-Lite default to minimal. |
| OpenRouter | Nothing is sent. OpenRouter applies the model default. |

Every OpenAI request sets `store: false`. Reasoning models also request
`reasoning.encrypted_content` for replay. Later requests omit reasoning with nothing
after it.

| `ReasoningConfig` | Values and checks |
|---|---|
| `openai(effort, include_summaries)` | `none`, `minimal`, `low`, `medium`, `high`, `xhigh`, `max`, validated per model. An effort the model lacks, or any reasoning config on the `gpt-4.1` models, is `Error::InvalidRequest`. `include_summaries: true` sends `reasoning.summary: "auto"`. |
| `anthropic(budget_tokens)`, `anthropic_with_effort(budget, effort)` | A manual budget must be at least 1,024 (zero also fails) and below `max_tokens` unless `interleaved_thinking` is `Some(true)`. The maximum is 52,000 on Opus 4.5 and Sonnet 4.6 and 102,400 on Opus 4.6. Fable 5.x, Mythos 5.x, Opus 5.5, Opus 5, Opus 4.8, Opus 4.7, Sonnet 5.5, Sonnet 5, and Haiku 5.5 reject manual budgets (`Error::InvalidRequest`) but accept all five efforts. Effort is sent as `output_config.effort`. Opus 4.5 accepts `low` through `high`. Opus 4.6 and Sonnet 4.6 also accept `max`. Older models accept no effort. |
| `anthropic_adaptive()`, `anthropic_adaptive_with_effort(effort)` | Claude 4.6 and later (`Error::InvalidRequest` on others). Efforts as above. |
| `gemini(level, include_summaries)` | `minimal`, `low`, `medium`, `high`, or `xhigh`. JSON stores `"MINIMAL"` through `"XHIGH"`. Requests use lowercase. Unsupported levels return `Error::InvalidRequest`. 3 Pro rejects minimal and medium. 3.1 Pro, 3.7 Flash, 3.8 Flash, Gemini 4, and 2.5 reject minimal. Gemini Helium accepts all five levels. Gemini 4 Neon and Hydrogen also accept xhigh. 2.0 Flash rejects every level. `thinking_summaries` is `"auto"` with summaries and `"none"` without. |
| `google(budget, include_summaries)` | Converts the budget to a `thinking_level` and validates it as above. A negative budget leaves the level unset (model default). Zero selects minimal except on 2.5 Pro and 2.5 Flash (error) and 2.5 Flash-Lite (unset). Positive budgets through 4,096 select low, through 16,384 select medium, and above that select high. Requests include `thinking_summaries` but never the budget. |
| `openrouter(OpenRouterReasoning)`, `openrouter_effort(effort)` | The only variant OpenRouter takes. `effort` or `max_tokens`, not both (`Error::InvalidRequest`). `ReasoningConfig::to_openrouter()` converts the other variants explicitly. |

### Tool calls (arko_ai)

| Setting | Default | Notes |
|---|---|---|
| `ToolConfig::tool_choice` | `None`. OpenAI, OpenRouter, and Gemini omit the field and use the provider's `auto`. Anthropic sends `{"type": "auto"}` | `Auto`, `Required`, `None`, or `Specific(name)`. Claude Fable 5.1 and 5.2, Mythos 5.1 and 5.2, Opus 5.5, and Sonnet 5.5 reject forced choices (`Required` or `Specific`) before sending with `Error::InvalidRequest`. A manual thinking budget also rules out a forced choice. Both checks apply on Anthropic and on OpenRouter for registered Claude models with `anthropic/` slugs. OpenRouter reasoning counts as a budget before Claude 4.6, as does `reasoning.max_tokens` on Opus 4.6 and Sonnet 4.6. A loaded OpenRouter catalog also rules out models without `tool_choice`. Check with `Model::supports_forced_tool_choice(config)`. |
| `ToolConfig::parallel_tool_calls` | `None`. Providers allow several calls by default | With `Some(false)`, OpenAI and OpenRouter send `parallel_tool_calls: false`. Anthropic sends `disable_parallel_tool_use: true` inside `tool_choice` unless the choice is `ToolChoice::None`. Gemini returns `Error::UnsupportedFeature`. |
| `ToolConfig::tools` empty | — | `GenerationConfig::offered_tools` treats an empty list as no tools. All providers omit tools, tool choice, and the parallel-call setting. |
| `ToolDefinition::strict` | `None`, not sent | Sent to OpenAI, Anthropic, and OpenRouter (for Claude on OpenRouter with the `structured-outputs-2025-11-13` beta header). Gemini ignores it without a warning. |
| Arguments that aren't valid JSON | — | Kept as text in `ToolCall::invalid_arguments` with `arguments: null`. Replayed verbatim to OpenAI and to OpenRouter `openai/` models, as `{}` to the others. |

### Conversation (arko_ai)

| Field | Default | Notes |
|---|---|---|
| `enable_cache` | `true` | `with_cache_disabled()`. Required when loading JSON. |
| `prompt_cache_key` | A random UUID per new conversation | Set with `with_prompt_cache_key`. Both OpenAI authentication methods send `prompt_cache_key`. ChatGPT OAuth also sends the key in `session-id`, `thread-id`, and `x-client-request-id`. OpenRouter sends `session_id` (at most 256 characters, otherwise `Error::InvalidRequest`). Loading preserves a saved key or creates one if missing. Give each agent or task its own conversation. |
| `system_message` | None | `with_system_message`. A `Role::System` message inside `messages` is `Error::InvalidRequest` on OpenAI, Anthropic, and Gemini. OpenRouter sends it as a system message. |
| `openai_turn_state` | None | The ChatGPT OAuth turn-state token of the current user turn, recorded by `add_assistant_message_from_response` and saved with the conversation. |

`add_assistant_message_from_response` keeps a model's own refusal but omits
classifier and content-filter refusals. Those must stay out of history. Anthropic and
Gemini reject history with another provider's reasoning artifacts
(`Error::InvalidRequest`), so you can't switch to them mid-conversation with that
history. OpenAI silently drops those artifacts. OpenRouter drops them with a debug
log. Both send the turn's text and tool calls. Only OpenRouter accepts
mid-conversation reasoning-effort updates. Other providers return
`Error::UnsupportedFeature`.

### Prompt caching (arko_ai)

Caching is on by default. Turning it off (`with_prompt_caching(false)` or
`Conversation::with_cache_disabled()`) takes effect only where the provider has a
switch:

| Provider | Caching | With caching off |
|---|---|---|
| Anthropic, and Claude on OpenRouter | Only through the top-level `cache_control` arko sends | Nothing is cached |
| OpenAI GPT-5.6 and GPT-6, API key | `prompt_cache_options.mode: "implicit"` | `"explicit"` with no breakpoints. Nothing is cached |
| OpenAI before GPT-5.6, API key | Automatic | Still cached. Can't be turned off (no warning) |
| ChatGPT OAuth, every model | Implicit, managed by the backend | Still cached. Ignored with a warning logged once |
| Gemini | Implicit, managed by Google | Still cached. Can't be turned off (no warning) |
| OpenRouter, other models | `prompt_cache_key` sent | No key sent. OpenAI GPT-5.6 and later get `"explicit"` mode. Other upstreams keep caching implicitly |

Every OpenAI request includes the conversation key. OpenRouter sends it as
`session_id` even with caching off. The key routes requests but doesn't enable
caching. Anthropic and OpenRouter also require `Model::supports_cache`.

`prompt_cache_lifetime` reports these lifetimes:

- Anthropic and Claude on OpenRouter use 5 minutes or 1 hour with
  `anthropic_cache_ttl: OneHour` or `long_prompt_cache`.
- OpenAI with an API key uses 30 minutes on GPT-5.6 and later or 12 hours with
  `long_prompt_cache`. For earlier models arko assumes a conservative 5 minutes.
- ChatGPT OAuth uses 30 minutes.
- Gemini and other OpenRouter models report `Unknown`.

`GenerationConfig::prompt_cache_lifetime_seconds` overrides these values except on
uncached requests. Models without cache support report `Disabled`. This includes the
OpenAI Pro models, `o3-pro`, `gemini-2.0-flash`, and OpenRouter catalog models
without cache prices. Turning caching off also gives `Disabled` on Anthropic, Claude
on OpenRouter, and GPT-5.6 and later with an API key.
`LLMClient::prompt_cache_lifetime(&model, &config)` reads `config.prompt_caching`,
not `Conversation::enable_cache`.

### ChatGPT OAuth (arko_ai)

Requests over ChatGPT OAuth go to the Codex backend and differ from API-key requests:

- They always stream. `generate_text` collects the stream, so the stream idle timeout
  applies to it too.
- `max_tokens` is never sent. The model's own output limit applies.
- Caching is implicit and can't be turned off. The conversation's `prompt_cache_key` goes
  in the body and in the `session-id`, `thread-id`, and `x-client-request-id` headers. The
  backend derives cache affinity from `session-id`.
- The client and its clones share the backend's routing cookies (`__oailb` and
  `__cflb`) in memory. Later OAuth requests send them only to the host that set them.
  The client ignores other cookies, honors Max-Age and Expires, and sends Secure
  cookies only over HTTPS.
- Without a reasoning config, `effort: "medium"` is sent to GPT-5.x and GPT-6 models.
  `openai_reasoning_mode` is omitted and warns once, because the backend does not accept
  `reasoning.mode`.
- `openai_service_tier` accepts Fast mode (`service_tier: "priority"`) on models
  where Codex offers it. Other models return `Error::InvalidRequest`. `Default` sends
  no tier. Flex and Auto return `Error::UnsupportedFeature`. Every request carries
  Codex's `x-codex-routing-hint` header (`model=<model>` plus `;tier=priority` in
  Fast mode). Fast calls use API Fast rates for estimates but aren't billed.
  `UsageInfo::service_tier` records the requested tier. Like Codex, arko ignores the
  backend's `service_tier` because it can report `default` or `auto` for Fast calls.
- GPT-5.4 and GPT-5.5 snapshot IDs are sent without their date.
- `chatgpt_oauth_max_input_tokens(id)` caps the input at 500,000 tokens for GPT-6.2
  Sol, GPT-6.1 Sol, and GPT-6.1 Terra. The cap is 272,000 for other models. A lower
  model limit takes precedence. Raise the window with `LLMClient::chatgpt_windows()`
  up to `max_context_window` in Codex's catalog (872,000 for GPT-5.6 and GPT-6
  models). `LLMClient::max_input_tokens(&model)` and
  `ModelCallUsage::max_input_tokens` report the effective limit. The client doesn't
  check requests against it.
- `add_assistant_message_from_response` records the first `x-codex-turn-state` token
  the backend returns in a user turn. Later requests in the turn echo it, including
  tool-result follow-ups and retries.
- Usage is billed as `BillingKind::Subscription`, so `billed()` is zero, and the list-price
  estimate stays in `total_cost`. Plan usage from the `x-codex-*` headers is in
  `ModelCallUsage::plan_usage`, with the credits (`x-codex-credits-*`) in
  `PlanUsage::credits`. With several accounts, `ModelCallUsage::account` names the one
  that served the call.
- A request rejected with HTTP 401 `token_expired` is refreshed and resent once. A
  token refresh times out after 60 seconds (`Error::HttpError`, transient).

See [OpenAI Responses](arko_ai-guide.md#openai-responses-replay-prompt-caching-and-chatgpt-oauth).

### Tool images and Gemini 3.x (arko_ai)

`ToolResult::with_images` attaches images to a result.
`Model::accepts_tool_result_images()` tells you whether the images stay inside that
result.

| Provider | Result images |
|---|---|
| OpenAI (API key and ChatGPT OAuth) | Inside `function_call_output.output` |
| Anthropic | Inside `tool_result.content` |
| Gemini 3 and later | Inside `function_result.result` |
| Gemini 2.x, and OpenRouter | In a user turn after all results. Each image follows `Image from tool {name}, call {call_id}: {label}` (`unidentified` without a call ID). |

Anthropic and Gemini accept only base64 images (`Image::Url` is
`Error::UnsupportedFeature`). OpenAI and OpenRouter also send image URLs. A model
without image input rejects any image, result images included, before sending
(`Error::UnsupportedFeature`).

User images follow the text in the same message. OpenAI sends `input_image` items,
Anthropic and Gemini send `image` blocks, and OpenRouter sends `image_url` parts.
`Model::image_refusal(image)` checks support before building a request. Models
without image input reject all images. Anthropic, Gemini, Claude Code, and
Antigravity reject URLs (Claude Code would pass the URL as text). Gemini also rejects
GIFs. `Model::sendable_image(image)` can shrink images to fit `Model::image_limits`
unless it can't read them or shrink them enough.

Gemini 3 and later append the rest of a tool-result message to its last
`function_result`. This includes `ask_user` answers, recovery notes, and environment
details. They also append subsequent text and image messages up to the next assistant
or tool-result message. A blank line separates text from nonempty output. Images
follow the result's own images. Text immediately before an image in the same message
becomes its label.

Anthropic keeps the other content in the same user message in its original order.
Arko's builders put `tool_result` blocks first. Subsequent messages stay separate.
OpenAI, OpenRouter, and Gemini 2.x send everything else as separate user input after
the results. See [Tool images](arko_ai-guide.md#tool-images).

### Retries and timeouts (arko_ai)

arko_ai retries a model request only on ChatGPT OAuth after HTTP 401. On
`token_expired` it refreshes the token and resends once. For other 401s it rereads
the credential store if configured and resends once if the store has newer
credentials.

`Error::retry_class()` returns `Permanent`, `Transient`, `Capacity`, or `UsageLimit`.
HTTP 408, 409, 429, and 5xx are retryable unless the body reports a permanent error
(for example, quota, authentication, invalid request, context length, or content
policy).

- `usage_limit_reached` indicates a plan limit (`UsageLimit`).
- An overload code like `overloaded_error` or `service_unavailable` gives `Capacity`
  if the status is retryable or absent.
- Other errors reported after HTTP 200 are `Transient`, as are connection failures,
  timeouts, and `Error::StreamTruncated`.

`Error::kind()` identifies the cause (`ErrorKind`) without changing the retry class.
The error code takes precedence:

| Code | Kind |
|---|---|
| `invalid_api_key`, `authentication_error`, `token_expired`, `invalid_grant` | `Authentication` |
| `permission_error`, `unsupported_country_region_territory` | `Permission` |
| `insufficient_quota`, `billing_error`, `payment_required`, `quota_exceeded`, Codex spending limits | `Billing` |
| `context_length_exceeded` | `ContextOverflow` |
| `request_too_large`, `string_above_max_length` | `RequestTooLarge` |
| `model_not_found`, `not_found_error` | `NotFound` |
| Policy codes | `Refusal` |

If the code doesn't identify the cause, arko checks the HTTP status (401, 402, 403,
404, 413, or 501) and then looks for documented phrases in the rejection message:

- Anthropic uses "prompt is too long" and "input length and max_tokens exceed context
  limit".
- OpenAI, the ChatGPT backend, and OpenRouter use "exceeds the context window" and
  "maximum context length".
- Gemini uses "exceeds the maximum number of tokens allowed" and "API key not valid".
- Arko also checks for "string too long".

Other rejected requests give `InvalidRequest`. Rate limits, capacity errors, server
errors, and network failures give `Unknown`. If a provider changes the wording, the
fallback is `Unknown` or `InvalidRequest` rather than a different diagnosis. Arko's
`AuthenticationFailed` and `MissingApiKey` both give `Authentication`.

`BackoffPolicy` has no default. `BackoffPolicy::new(initial, max)` doubles the delay
from `initial` to `max`. Jitter selects a wait between half and all of the current
delay. A server hint sets a minimum with jitter added above it. Hints are capped at
30 days.

Model requests have no total deadline. GPT Pro can reason silently for over an hour,
so by default the client waits as long as the connection stays open.
`LLMClient::with_stream_idle_timeout(duration)` limits the gap between chunks of a
streamed response. Allow plenty of time, for example 2 hours. Expiry returns a
transient `Error::StreamTruncated` naming the timeout. It doesn't cover the wait for
headers or nonstreaming responses (`generate_text` except over ChatGPT OAuth).
Connecting times out after 30 seconds and a token refresh after 60 seconds. See [Long requests](arko_ai-guide.md#long-requests).

### Embeddings (arko_ai)

| Setting | Default | Notes |
|---|---|---|
| `EmbeddingClient::new()` | No Voyage key | `with_voyage_api_key`, or `from_env()` (reads `VOYAGE_API_KEY`, blank counts as unset). `with_voyage_client(VoyageClient::new(key).with_base_url(url))` replaces the base URL `https://api.voyageai.com/v1`. Without a key, `embed` fails with `Error::MissingApiKey` after the local checks. |
| `EmbeddingConfig::new(provider, model_id)` | No default model | An unsupported model is `Error::ModelNotSupported` when embedding or counting tokens. |
| `EmbeddingConfig::output_dimensionality` | `None` omits the field (model default of 1,024) | 256, 512, 1,024, or 2,048. Other values return `Error::InvalidDimension` before sending. |
| `voyage_input_type` | `None`, not sent | `Document`, `Query` (for search queries). |
| `voyage_truncation` | `None`, `truncation: false` is sent | Voyage defaults to `true`. Whatever you set, arko rejects inputs over 32,000 tokens locally with `Error::TokenLimitExceeded`. They never reach Voyage for truncation. Split long inputs first. |
| `tokenizer_revision` | `None`, `main`, unpinned | Before sending, arko counts tokens locally with the `voyageai/<model>` tokenizer. It downloads the tokenizer from the Hugging Face Hub on first use and caches it per repository and revision (`HF_HOME`, `HF_ENDPOINT`). A failed download returns `Error::TokenizerError` without sending a request to Voyage. A missing revision (Hub 404) names the repository and revision in the error. |
| `hf_token` | `None`, the Hugging Face token saved on the machine (`$HF_HOME/token`, else `~/.cache/huggingface/token`), if any | Never serialized, and redacted in `Debug`. After loading a config, set it again with `with_hf_token`, in code or from an environment variable the application reads. A config saved with it by an earlier version still loads it. No registered model requires a token. |

Before sending, arko checks the dimension, the 32,000-token limit per input, the
model's total token limit per request, and the 1,000-input limit in that order.
Voyage doesn't publish a total token limit for `voyage-code-4`, so arko skips that
check.

Vectors come back in input order. Missing, duplicate, wrong-dimension, non-finite, or
all-zero vectors return a permanent `Error::JsonError` of kind `Unknown`. An HTTP 200
body that fails to parse gives the same error. Voyage may have billed the request.

arko_ai doesn't retry embedding requests. Errors preserve the status and body. HTTP
400, 401, and 403 are permanent. HTTP 429 and 500 are transient. HTTP 502, 503, and
504 ("Service Unavailable", "high traffic") give `Capacity`. See [Voyage embeddings](arko_ai-guide.md#voyage-embeddings).

### OpenRouter (arko_ai)

See [OpenRouter](arko_ai-guide.md#openrouter) for all options. The following defaults apply:

- No attribution or metadata headers. Enable them with
  `OpenRouterClient::with_app_attribution`.
- Arko doesn't fetch a catalog by default. `Model::openrouter(slug)` has unknown
  limits and prices. Only arko's own checks apply. Load a catalog with
  `fetch_models`, `fetch_user_models`, or `set_catalog` to check slugs and settings.
  Unlisted slugs return `Error::ModelNotSupported` unless they start with `@`. Using
  `temperature`, `max_tokens`, `verbosity`, `reasoning`, `tools`, or `tool_choice` on
  a model that doesn't list it returns `Error::InvalidRequest`.
- Every request sends `session_id`. Only cached requests send `prompt_cache_key` and,
  for Claude, `cache_control`.
- `auto_exacto` defaults to `CacheAware`. A tool request with caching on sends
  `provider.sort: "price"` if the model charges for cache writes. This disables Auto
  Exacto to keep sticky routing and the cache. Arko checks the catalog or, without
  one, assumes every `anthropic/` and `openai/` slug charges for writes.
  `AllowAutoExacto` never adds the sort. `DisableAutoExacto` always adds it on tool
  requests. An explicit `sort` or `order` or a `:exacto`, `:nitro`, or `:floor`
  variant takes precedence.
- `fallback_models` is off. If enabled, OpenRouter tries the next model after an
  error, including a refusal. Another model may answer a refused prompt.
- Requests send `provider` preferences, `user`, and `service_tier` only when set.
  Only `openrouter/auto` and `openrouter/auto-beta` use `auto_router`.
- `GenerationConfig::openrouter` overrides `with_default_options`. The `provider` and
  `auto_router` objects merge field by field. All other options replace the entire
  default value, including lists and maps. A request can't unset a default.
- `ReasoningConfig` variants of other providers are dropped with a warning, not
  converted.
- `Conversation::add_reasoning_effort_update` works only on OpenRouter. The other
  providers reject it with `Error::UnsupportedFeature`. OpenRouter requests reject two
  adjacent updates, an update before tool results, updates with pro reasoning or `-pro`
  models, and an update to `none` on Claude.

### Persisted data (arko_ai)

- `GenerationConfig` still reads the old `temperature_specified` flag. `false` omits
  the temperature. `true` without a `temperature` means 0.0. Without the flag, a
  supplied `temperature` is sent.
- `Conversation` requires `model`, `enable_cache`, and `messages`. It keeps the saved
  key, including old `arko:conversation:<uuid>` keys. Loading replaces saved data for
  a registered model with the current registry entry. Other IDs keep their saved
  data.
- `ToolResult` requires `is_error`. `images` defaults to none.
- `ReasoningArtifact` loads the old single-item `OpenAIEncryptedReasoning` as a
  one-item list.
- A `GenerationResponse` saved without a `stop_reason` loads with `Other("unknown")`.
- Older `ModelCallUsage` and `PlanUsage` records load without `account`, `credits`,
  and `extra_usage` if saved before those fields existed.
- `UsageInfo` defaults `billing` to `Metered`. Without `billed_cost`, `billed()`
  returns `total_cost`. Anthropic records saved before cache counts were added back
  include only uncached input in `input_tokens`.
- `EmbeddingConfig` reads `hf_token` from older configs but never writes it.
- Gemini 3 and later combine a saved tool result with text or images in the same
  message and user messages that follow before the next assistant message. The first
  request after an upgrade misses Gemini's cache from that message onward.

### Example binaries (arko_ai)

`llm_client_cli` and `embeddings_demo` load a `.env` file. `oauth_cache_probe` doesn't.

#### `chatgpt_accounts_check`

Reads usage for each account. Pass `--auth PATH` once per account in priority order.
`--model` defaults to `gpt-6-luna`. Use `--user-agent` to set the user agent.
`--request` sends one short request through the list. `--portability` sends the first
account's encrypted reasoning to the second. See [Several ChatGPT accounts](arko_ai-guide.md#several-chatgpt-accounts).

#### `llm_client_cli`

The `text`, `chat`, and `models` commands use credentials from `LLMClient::from_env`.

| Flag | Default | Notes |
|---|---|---|
| `-m`, `--model` | Required | A registered ID or an alias. Drop the date or `-preview` for an alias. Claude also accepts dotted versions like `claude-opus-4.5`. An ID with `/` is an OpenRouter slug. |
| `-s`, `--system`, `-t`, `--temperature`, `-n`, `--max-tokens` | Unset, not sent | A temperature for a Claude model that takes none prints a warning. |
| `-r`, `--reasoning` | Off | OpenAI reasoning models get no reasoning config (default effort, no summaries). Other OpenAI models return an error. Claude gets adaptive thinking without an effort where supported. For manual budgets, Claude gets half of `--max-tokens` or the output limit, bounded to 1,024–16,000. Gemini uses its default level with thought summaries. OpenRouter gets `enabled: true`. |
| `--reasoning-level`, `--reasoning-effort` | Unset | Set an effort (OpenAI with summaries, adaptive Claude, or OpenRouter), a level (Gemini), or a token budget (manual Claude, Gemini, or OpenRouter). The flags must agree unless you pair a Claude budget with an effort. |
| `--reasoning-mode` | Unset | `standard` or `pro`, for OpenAI GPT-5.6 and GPT-6 API-key requests (only `standard` on GPT-6.3 Astra), or through OpenRouter. ChatGPT OAuth omits it. An error for other providers. |
| `--long-context` | Off | |
| `text -p`, `--prompt` | Required | `-i`, `--image PATH`. `--stream`. |
| `--codex-auth`, `--codex-auth-json PATH` | Off | Reads OpenAI credentials from Codex's `auth.json` at the default location or PATH and keeps them in sync with the file. Skips `OPENAI_OAUTH_*` variables. |

#### `embeddings_demo`

The demo uses `voyage-4-lite` with 256 dimensions and `Document` input. It skips the
request without `VOYAGE_API_KEY`.

#### `oauth_cache_probe`

`--out DIR` is required. Choose a new or empty directory unless `--summarize-only` is
set to recompute the summary of an earlier run.

| Flag | Default | Notes |
|---|---|---|
| `--auth-file` | Codex `auth.json` | |
| `--model` | `gpt-6-astra` | Registered OpenAI ID |
| `--effort` | `xhigh` | |
| `--conversations` | 3 | Can't be combined with `--idle-gap SECS` |
| `--turns` | 15 | Defaults to 2 with `--idle-gap SECS` |
| `--label` | `baseline` | |

Use `--legacy` with its request flags and `--reasoning-context` to compare request
formats.


## arko_agents

`AgentConfig` defines a tool-using agent built on arko_ai. A `Task` holds one run. `AgentRuntime` spawns it as a Tokio task that streams `AgentEvent`s and accepts `UserCommand`s.

See [arko_agents guide](arko_agents-guide.md) · [interactive terminals](interactive-terminals.md) · [context management](context-efficiency.md)

Most items are re-exported at the crate root (`arko_agents::AgentConfig`). The tables include module names for the rest. Import `agent_config::PathSafetyPolicy`, `task::CANCELLED_BY_USER`, and `mcp::McpTool` from their respective modules. The `parsing` module exports `parsing::PromptBuilder`, `parsing::remove_output_based_only_markers`, and the `parsing::DEFAULT_*` constants. For skills, use `skill::{LoadedSkill, SkillLoadError}` and `skill::types::SkillFrontmatter`. The built-in tools are under `builtins` (`arko_agents::builtins`). Items in `terminal` (Unix and Windows only) and `utils` also need their module names.

### Map (arko_agents)

#### Map of agent configuration (arko_agents)

| Item | What it is | Code | Docs |
|---|---|---|---|
| `AgentConfig` | An agent's role, instructions, model, tools, and policies. Serializable. No `Default`. | `arko_agents/src/agent_config.rs` | [AgentConfig (arko_agents)](#agentconfig-arko_agents) |
| `AgentConfig::builder`, `AgentConfigBuilder::new` | Starts a builder with `id`, `name`, and an `AgentLLMConfig`. | `arko_agents/src/agent_config.rs` | [Agent configuration](arko_agents-guide.md#agent-configuration) |
| `AgentConfigBuilder::{role_description, instructions, tool_config, environment_details_config, complete_task_summary_prompt_override, parsing_config_override, error_recovery_config, llm_error_policy, llm_retry_config, user_command_timeout_seconds, user_reminder, skills_config, monitoring, refusal_fallback, build}` | One setter per field. `build` fails without `role_description` or `instructions`, gives unset fields their defaults, and runs `validate`. | `arko_agents/src/agent_config.rs` | [AgentConfig (arko_agents)](#agentconfig-arko_agents) |
| `AgentConfig::load_from_path`, `AgentConfig::save_to_path` | Load JSON without validating. Save pretty JSON through a temporary file and a rename. | `arko_agents/src/agent_config.rs` | [Persisted data (arko_agents)](#persisted-data-arko_agents) |
| `AgentConfig::validate` | Checks retry timing, monitors, and tool time limits. The command timeout and reminder interval must each be at least 1. The model must support any forced tool choice, and the refusal fallback must use the same provider. Failures return `ArkoAgentsError::BuilderError`. | `arko_agents/src/agent_config.rs` | [AgentConfig (arko_agents)](#agentconfig-arko_agents) |
| `AgentConfig::{id, name, role_description, instructions, llm_config}` | Required fields. `name` heads the system prompt and is the `agent_name` tools receive. | `arko_agents/src/agent_config.rs` | [Agent configuration](arko_agents-guide.md#agent-configuration) |
| `AgentConfig::tool_config` | The agent's `AgentToolConfig`. | `arko_agents/src/agent_config.rs` | [Tools (arko_agents)](#tools-arko_agents) |
| `AgentConfig::environment_details_config` | The built-in environment details (`EnvironmentDetailsConfig`). | `arko_agents/src/agent_config.rs` | [Environment details and reminders (arko_agents)](#environment-details-and-reminders-arko_agents) |
| `AgentConfig::error_recovery_config`, `ErrorRecoveryConfig::on_tool_execution_error`, `ToolErrorPolicy::{InformAgentAndContinue, PauseAndAwaitApproval, FailTask}` | How the agent handles failed tool calls. | `arko_agents/src/agent_config.rs` | [Tool errors](arko_agents-guide.md#tool-errors) |
| `AgentConfig::llm_error_policy`, `LLMErrorPolicy::{RetryThenPauseAndAwaitApproval, RetryThenInformAgent, InformAgentAndContinue, PauseAndAwaitApproval}` | How the agent handles failed model requests. | `arko_agents/src/agent_config.rs` | [Model-call recovery (arko_agents)](#model-call-recovery-arko_agents) |
| `AgentConfig::llm_retry_config` | Model-call recovery timing (`LLMRetryConfig`). | `arko_agents/src/agent_config.rs` | [Model-call recovery (arko_agents)](#model-call-recovery-arko_agents) |
| `AgentConfig::user_command_timeout_seconds` | Opt-in limit on each wait for a command. | `arko_agents/src/agent_config.rs` | [AgentConfig (arko_agents)](#agentconfig-arko_agents) |
| `AgentConfig::user_reminder`, `UserReminder { content, frequency }`, `UserReminder::{new, initial_only, every_message, every_n_messages}`, `ReminderInjectionFrequency::{InitialTaskPromptOnly, EveryUserMessage, EveryNUserMessages}` | Text to append to user messages under `# Reminder` and how often to append it. | `arko_agents/src/agent_config.rs` | [Environment details and reminders (arko_agents)](#environment-details-and-reminders-arko_agents) |
| `AgentConfig::skills_config` | Skill sources and embedded skills (`SkillsConfig`), read by `SkillManager::load`. | `arko_agents/src/agent_config.rs` | [Skills, MCP, and terminals (arko_agents)](#skills-mcp-and-terminals-arko_agents) |
| `AgentConfig::monitoring` | Opt-in model-call monitors (`MonitoringConfig`). | `arko_agents/src/agent_config.rs` | [Monitoring (arko_agents)](#monitoring-arko_agents) |
| `AgentConfig::refusal_fallback` | An optional `AgentLLMConfig` for a single retry of a refused turn. | `arko_agents/src/agent_config.rs` | [Refusals (arko_agents)](#refusals-arko_agents) |
| `AgentConfig::claude_code`, `ClaudeCodeSettings { cli_path, cli_args, setting_sources, replace_system_prompt, env, allow_commands_outside_workspace, allowed_command_paths, dangerously_allow_all_commands, command_rules }`, `ClaudeCodeSettings::command_guard`, `AgentConfig::runs_in_claude_code` | CLI settings for agents that use Claude Code models. | `arko_agents/src/claude_code.rs` | [Claude Code models](arko_agents-guide.md#claude-code-models) |
| `claude_code::{BUILT_IN_TOOLS, READ_ONLY_BUILT_IN_TOOLS, UNSUPPORTED_BUILT_IN_TOOLS, is_built_in_tool, built_in_path_parameters}`, `ClaudeCodeTools::{read_only, editing, shell, web, all}` | Claude Code offers built-in tools listed in `available_tool_names`. Read-only calls don't wait for a task snapshot. `built_in_path_parameters` identifies inputs subject to the workspace path policy. | `arko_agents/src/claude_code.rs` | [Claude Code models](arko_agents-guide.md#claude-code-models) |
| `claude_code::HELD_FOR_COMPACTION` | The `ToolRejected` reason hosts can check for calls held until compaction. | `arko_agents/src/claude_code.rs` | [Claude Code models](arko_agents-guide.md#claude-code-models) |
| `Task::{claude_code_session, claude_code_synced, claude_code_directory}`, `Task::move_to(directory)` | Tracks the Claude Code session to resume, how much of the conversation it has, and the CLI directory. `move_to` changes the task's working directory and rewrites its prompt. The session stays in the original directory so Claude Code can find it. The runtime redirects `Bash`, `PowerShell`, `Glob`, `Grep`, and path arguments to the task directory. It also adjusts paths for `Read`, `Edit`, `Write`, and `NotebookEdit`. | `arko_agents/src/task/mod.rs` | [Claude Code models](arko_agents-guide.md#claude-code-models) |
| `Task::refresh_copy(&self, copy: &mut Task)` | Updates `copy` to match the task, as `*copy = task.clone()` would, but reuses unchanged messages and images. The workflow task journal compares images instead of copying them at each safe point. | `arko_agents/src/task/copy.rs` | [Running tasks](arko_agents-guide.md#running-tasks) |
| `AgentConfig::handover`, `HandoverConfig { at_input_tokens, at_context_fraction, report_request, compact_in_claude_code }`, `HandoverConfig::{at_input_tokens, at_context_fraction, threshold, report_request, validate}` | Opt-in conversation handover and its threshold. | `arko_agents/src/handover.rs` | [Conversation handover (arko_agents)](#conversation-handover-arko_agents) |
| `handover::{HANDOVER_REPORT_TOOL_NAME, HANDOVER_REPORT_PARAM_NAME, report_tool_definition}` | Native agents with `handover` enabled submit reports through `handover_report`. The runtime handles the tool directly outside the `ToolRegistry`. `AgentConfig::validate` rejects a tool of the same name when `handover` is enabled. | `arko_agents/src/handover.rs` | [Conversation handover (arko_agents)](#conversation-handover-arko_agents) |
| `HandoverHook::{on_handover, handover_config, on_compaction}`, `handover::same_skills`, `HandoverSeed { task_prompt, context, ids }`, `HandoverSeed::{for_task, for_chat, message}`, `handover::unanswered_user_messages`, `AgentRuntime::with_handover_hook` | When a conversation is replaced, the host hook supplies the first message and optionally a new configuration with the same model. After Claude Code compaction, the hook returns context to restore for the agent. | `arko_agents/src/handover.rs` | [Conversation handover (arko_agents)](#conversation-handover-arko_agents) |
| `Task::latest_request`, `RequestRecord` (`Unrecorded`, `NoRequest`, `Latest`), `LatestRequest` (`sent_at`, `sent_instant`, `input_tokens`, `cached_tokens`, `cache_write_tokens`, `cache_lifetime_secs`, `cache_lifetime()`) | The latest completed request in this conversation sets the prompt-cache timing. `sent_at` is no later than cache use. For Claude Code it marks the last handoff to the CLI before the response. `sent_instant` records the same moment on the sending process's monotonic clock and isn't saved. Handover, compaction, cutting back, and branching reset the record to `NoRequest`. Older tasks without a record load as `Unrecorded`. | `arko_agents/src/task/latest_request.rs` | [When a conversation's cache expires](arko_agents-guide.md#when-a-conversations-cache-expires) |
| `Task::{handover_requested, handovers, conversation_usage_start, conversation_model_call_start}`, `HandoverRequest` (with the `report` given with the tool, until the next turn boundary), `HandoverRecord`, `Task::{start_fresh_conversation, current_conversation_context_size}`, `handover::{DEFAULT_REPORT_REQUEST, DEFAULT_TEXT_REPORT_REQUEST, DEFAULT_CHAT_REPORT_REQUEST, default_report_request, MAX_REPORT_REQUEST_BYTES, REPORT_HEADING, REPORT_INTRODUCTION}`, `HandoverConfig::chat_report_request` | Pending and past handovers, usage offsets for the current conversation, and runtime helpers. | `arko_agents/src/task/mod.rs`, `arko_agents/src/handover.rs` | [Conversation handover (arko_agents)](#conversation-handover-arko_agents) |
| `AgentConfig::complete_task_summary_prompt_override` | Replaces the description of `complete_task`'s `summary` parameter. | `arko_agents/src/agent_config.rs` | [AgentConfig (arko_agents)](#agentconfig-arko_agents) |
| `AgentConfig::parsing_config_override`, `AgentConfig::get_tool_parsing_config` | Output-based tag syntax. The getter returns the override or `ToolParsingConfig::default()`. | `arko_agents/src/agent_config.rs` | [AgentConfig (arko_agents)](#agentconfig-arko_agents) |
| `AgentConfig::{should_auto_approve_tool, get_path_safety_policy, is_parallel_safe, allows_batched_calls_for_tool, asks_one_tool_call_per_turn, is_native_tool_calling}` | Queries that resolve per-tool overrides against the agent's defaults, as the runtime does. | `arko_agents/src/agent_config.rs` | [Tools (arko_agents)](#tools-arko_agents) |
| `AgentLLMConfig { model, generation_config }` | An `arko_ai::Model` and its `arko_ai::GenerationConfig`. Saved as `provider`, `model_id`, a model snapshot, and `generation_config`. | `arko_agents/src/agent_config.rs` | [AgentConfig (arko_agents)](#agentconfig-arko_agents) |

#### Map of tool configuration (arko_agents)

| Item | What it is | Code | Docs |
|---|---|---|---|
| `AgentToolConfig` | Offered tools, calling mode, approvals, workspace path policy, parallel calls, and time limits. Implements `Default`. | `arko_agents/src/agent_config.rs` | [Tools (arko_agents)](#tools-arko_agents) |
| `AgentToolConfig::available_tool_names` | The tools offered besides `complete_task`. | `arko_agents/src/agent_config.rs` | [Tools (arko_agents)](#tools-arko_agents) |
| `AgentToolConfig::nested_only_tool_names`, `AgentToolConfig::{runnable_tool_names, is_nested_only}` | Nested-only tools are available through `NestedCalls` inside another call. The model never sees them as offered tools. The agent can run both offered and nested-only tools. | `arko_agents/src/agent_config.rs` | [Tools (arko_agents)](#tools-arko_agents) |
| `Tool::offered_definition`, `AgentToolConfig::offered_tool_definition` | The tool definition offered for a given agent configuration. Defaults to `definition()`. A tool can describe its nested-only tools here. Built-in tools can also customize their definitions. | `arko_agents/src/tool/mod.rs`, `arko_agents/src/agent_config.rs` | [Tools (arko_agents)](#tools-arko_agents) |
| `AgentToolConfig::tool_calling_mode`, `ToolCallingMode::{Native, OutputBased}` | Native tool calling, or legacy calls parsed from the response text. | `arko_agents/src/agent_config.rs` | [Tool calling modes](arko_agents-guide.md#tool-calling-modes) |
| `AgentToolConfig::default_auto_approve_tool_use` | Whether calls run without approval unless a per-tool entry says otherwise. | `arko_agents/src/agent_config.rs` | [Tools (arko_agents)](#tools-arko_agents) |
| `AgentToolConfig::default_out_of_workspace_path_policy`, `agent_config::PathSafetyPolicy::{AutoReject, RequireApproval, AutoApprove}` | Policy for path parameters outside the working directory. | `arko_agents/src/agent_config.rs` | [Approvals and workspace paths](arko_agents-guide.md#approvals-and-workspace-paths) |
| `AgentToolConfig::one_tool_call_per_turn` | Opt-in, one tool call per response. | `arko_agents/src/agent_config.rs` | [Tools (arko_agents)](#tools-arko_agents) |
| `AgentToolConfig::tool_timeout_seconds`, `DEFAULT_TOOL_TIMEOUT_SECONDS` | The host-side time limit of a tool call. The constant is 1,200 seconds. | `arko_agents/src/agent_config.rs` | [Tool time limit](arko_agents-guide.md#tool-time-limit) |
| `AgentToolConfig::tool_specific_configs`, `PerToolConfigOverride { auto_approve_tool_use, parallel_safe, out_of_workspace_path_policy, tool_timeout_seconds, max_result_tokens }` | Per-tool overrides. Each `None` inherits the agent's setting. | `arko_agents/src/agent_config.rs` | [Tools (arko_agents)](#tools-arko_agents) |
| `AgentToolConfig::offered_tool_names`, `AgentToolConfig::tool_timeout` | The offered names (`available_tool_names` plus `complete_task`, without `complete_task` under `text_reply_ends_task`), and a tool's effective time limit. | `arko_agents/src/agent_config.rs` | [Tools (arko_agents)](#tools-arko_agents) |
| `AgentToolConfig::result_limits`, `ToolResultLimits { overflow_guard, margin_tokens, max_result_tokens }`, `ToolResultLimits::{is_default, without_overflow_guard, margin_tokens, max_result_tokens}` | Host-side limits on tool results added to the conversation. The overflow guard defaults to on. The per-result cap is optional. The model doesn't see the settings. | `arko_agents/src/agent_config.rs` | [Tool result size (arko_agents)](#tool-result-size-arko_agents) |
| `AgentToolConfig::max_result_tokens(tool_name)`, `PerToolConfigOverride::max_result_tokens` | The effective cap and the per-tool override. `null` disables the cap for that tool. | `arko_agents/src/agent_config.rs` | [Tool result size (arko_agents)](#tool-result-size-arko_agents) |
| `AgentToolConfig::read_file_line_ranges` | Opt-in. The built-in `read_file` takes `start_line` and `end_line`. | `arko_agents/src/agent_config.rs` | [Tool result size (arko_agents)](#tool-result-size-arko_agents) |
| `AgentToolConfig::text_reply_as_message` | When enabled, a plain-text reply without a tool call goes to the user as `MessageToUser`. The task continues. | `arko_agents/src/agent_config.rs` | [Tools (arko_agents)](#tools-arko_agents) |
| `AgentToolConfig::text_reply_ends_task`, `AgentToolConfig::ends_task_with_text` | When enabled, a plain-text reply without a tool call completes the task and becomes its summary. The agent isn't offered `complete_task`. `ends_task_with_text` checks this setting in native mode, the only mode it affects. | `arko_agents/src/agent_config.rs` | [Tools (arko_agents)](#tools-arko_agents) |
| `Task::reply_optional` | An opt-in setting for one run. If a response ends normally (`StopReason::EndTurn` or Claude Code's `end_turn`) without text or tool calls, the task completes with an empty summary instead of receiving a note. Truncated or paused responses and streams without a response still get the note. The host sets this per run. Resuming after a pause or crash preserves the setting. | `arko_agents/src/task/mod.rs` | [Tools (arko_agents)](#tools-arko_agents) |
| `AgentToolConfig::chat`, `AgentToolConfig::chat()` | Optional chat mode. A text reply ends the task. Neither the agent nor the host offers tools, including `complete_task`. Handover requests a plain-text summary and an answer to the user's latest message. Requires native mode without other listed tools or `text_reply_as_message`. | `arko_agents/src/agent_config.rs` | [Tool calling modes](arko_agents-guide.md#tool-calling-modes) |

#### Map of environment details (arko_agents)

| Item | What it is | Code | Docs |
|---|---|---|---|
| `EnvironmentDetailsConfig { current_working_directory, file_tree, file_tree_mode, current_datetime, operating_system }` | The built-in details. None is included by default. | `arko_agents/src/agent_config.rs` | [Environment details and reminders (arko_agents)](#environment-details-and-reminders-arko_agents) |
| `BuiltInEnvironmentDetail { include, placement, depth }` | Whether to include a detail, where to place it, and how deep to list the file tree. | `arko_agents/src/agent_config.rs` | [Environment details and reminders (arko_agents)](#environment-details-and-reminders-arko_agents) |
| `EnvironmentDetailPlacement::{SystemPrompt, InitialTaskPrompt, EachUserMessage}` | Where a detail goes. | `arko_agents/src/agent_config.rs` | [Environment details and reminders (arko_agents)](#environment-details-and-reminders-arko_agents) |
| `FileTreeMode::{Diff, Full}` | The file tree can appear as an initial snapshot followed by changes or in full at the configured position. | `arko_agents/src/agent_config.rs` | [File-tree context](context-efficiency.md#file-tree-context) |
| `DeveloperDefinableEnvironmentDetail { name, placement, content_provider, static_content_for_serde, dynamic_provider_name_for_serde }`, `DeveloperDefinableEnvironmentDetail::{new_static, new_dynamic_placeholder, missing_content_error}` | A host-defined detail passed to `Task::new`, with static content or a provider. | `arko_agents/src/agent_config.rs` | [Environment details and reminders (arko_agents)](#environment-details-and-reminders-arko_agents) |
| `DynamicContentProvider::{Static, Dynamic}` | Static text, or an `Fn(&Task) -> Result<String, String>` called when the detail is rendered. Not serialized. | `arko_agents/src/agent_config.rs` | [Environment details and reminders (arko_agents)](#environment-details-and-reminders-arko_agents) |

#### Map of model-call recovery and monitoring (arko_agents)

| Item | What it is | Code | Docs |
|---|---|---|---|
| `LLMRetryConfig { initial_delay_ms, max_delay_ms, max_elapsed_ms, jitter, capacity_retry, rate_limit_retry, usage_limit_policy, stream_idle_timeout_ms }`, `LLMRetryConfig::validate` | Timing of model-call recovery. | `arko_agents/src/agent_config.rs` | [Model-call recovery (arko_agents)](#model-call-recovery-arko_agents) |
| `LLMRateLimitRetryConfig { initial_delay_ms, max_delay_ms, max_wait_ms }` | Waits for short rate limits and capacity errors. | `arko_agents/src/agent_config.rs` | [Model-call recovery (arko_agents)](#model-call-recovery-arko_agents) |
| `LLMCapacityRetryConfig { initial_delay_ms, max_delay_ms }` | Opt-in indefinite waits for capacity errors. | `arko_agents/src/agent_config.rs` | [Model-call recovery (arko_agents)](#model-call-recovery-arko_agents) |
| `UsageLimitPolicy::{Pause, WaitUntilReset { max_wait_ms }}` | What a plan usage limit does. | `arko_agents/src/agent_config.rs` | [Model-call recovery (arko_agents)](#model-call-recovery-arko_agents) |
| `MonitoringConfig { plan_usage, cache }`, `MonitoringConfig::{is_empty, validate}` | The opt-in monitors. | `arko_agents/src/agent_config.rs` | [Monitoring (arko_agents)](#monitoring-arko_agents) |
| `PlanUsageThreshold { percent, action }`, `PlanUsageAction::{Pause, SlowDown { delay_ms }}` | A plan-usage threshold checked before each request and the action to take when reached. | `arko_agents/src/agent_config.rs` | [Monitoring (arko_agents)](#monitoring-arko_agents) |
| `CacheMonitorConfig { warmup_calls, window_calls, warn_below, pause_below }` | The prompt-cache efficiency monitor. | `arko_agents/src/agent_config.rs` | [Monitoring (arko_agents)](#monitoring-arko_agents) |

#### Map of tasks (arko_agents)

| Item | What it is | Code | Docs |
|---|---|---|---|
| `Task` | A serializable record of one run with its configuration, conversation, state, and usage. | `arko_agents/src/task/mod.rs` | [Running tasks](arko_agents-guide.md#running-tasks) |
| `Task::new(agent_config, initial_task_prompt, initial_cwd, developer_env_details)` | A `Pending` task with an empty conversation for the configured model. | `arko_agents/src/task/mod.rs` | [Quick start](arko_agents-guide.md#events-and-commands) |
| `Task::load_from_path`, `Task::save_to_path` | Load JSON. Save pretty JSON through a temporary file and a rename. | `arko_agents/src/task/mod.rs` | [Persisted data (arko_agents)](#persisted-data-arko_agents) |
| `Task::{id, agent_config_id, agent_config, initial_task_prompt, initial_task_images, conversation, current_state, start_time, end_time, developer_env_details, current_working_directory}` | The task ID, configuration, prompt, `arko_ai::Conversation`, state, timestamps, developer details, and working directory. The runtime moves prompt images after the text of the first message. `Task::initial_images` returns them before and after the move. | `arko_agents/src/task/mod.rs` | [Running tasks](arko_agents-guide.md#running-tasks) |
| `Task::{usage_history, model_call_usage_history}`, `Task::{total_usage, total_usage_cost, total_input_tokens, total_output_tokens, current_context_size, record_model_call_usage}` | Per-call usage and totals. `total_usage_cost` is the billed amount. ChatGPT OAuth calls add zero. | `arko_agents/src/task/mod.rs` | [Running tasks](arko_agents-guide.md#running-tasks) |
| `Task::{user_message_count, pending_native_tool_results, pending_native_tool_calls, pending_tool_images, pending_text_tool_results, deferred_tool_errors, runtime_messages, runtime_text_messages, fallback_for, fallback_calls, plan_usage_threshold_reported, monitor_pause, pending_context_injections, pending_context_images}`, `Task::{increment_user_message_count, set_state, get_run_time}` | Runtime state saved with the task between runs and helpers for updating it. `set_state` records `end_time` on entry to a terminal state. | `arko_agents/src/task/mod.rs` | [Persisted data (arko_agents)](#persisted-data-arko_agents) |
| `PendingContext { id, kind, text, host_ids, unidentified, given }`, `PendingKind` (`Context`, `Typed`, `DenialRest`), `Task::{next_context_item, context_records, context_records_from, initial_prompt_ids}`, `ContextRecord`, `RecordedPart`, `Holding` (`Recorded`, `Pending`, `NotHeld`, `Unknown`), `UnidentifiedContext`, `Task::{queue_context, holding, unidentified_context, record_held_ids, recorded_ids, pending_texts}` | Pending context items and a record of the items in each context message. Hosts can look up items by ID. Older items saved as bare text load as `unidentified` and can be identified only by their text. | `arko_agents/src/task/pending.rs` | [Running tasks](arko_agents-guide.md#running-tasks) |
| `Task::prepare_for_resumption_from_completed(prompt)`, `prepare_for_resumption_from_completed_with_images(prompt, images)` | Puts a `Completed` task back in progress with the prompt (and its images after it) as a new user message. | `arko_agents/src/task/mod.rs` | [Running tasks](arko_agents-guide.md#running-tasks) |
| `Task::prepare_for_resumption_with_user_response(response)`, `prepare_for_resumption_with_user_response_and_images(response, images)` | Answers an `AwaitingUserResponse` task before it runs again, with the answer's images after it. | `arko_agents/src/task/mod.rs` | [Running tasks](arko_agents-guide.md#running-tasks) |
| `Task::reconfigure(config)`, `Task::reconfigured`, `Task::claude_code_prompt_changed` | Resumes a pending, completed, or waiting task with a new configuration and the same model. The next run uses new tools and a system message built from `config`. The conversation and prompt cache key stay the same. Claude Code resumes with `--system-prompt-snapshot off`. | `arko_agents/src/task/mod.rs` | [Running tasks](arko_agents-guide.md#running-tasks) |
| `Task::request_report(request)`, `HandoverRequest::{report_only, request, report_only_request}`, `handover::{DEFAULT_REPORT_ONLY_REQUEST, DEFAULT_TEXT_REPORT_ONLY_REQUEST}` | Requests just a report from a completed, waiting, or cancelled task. The next run rejects other calls until the report arrives and completes the task with the report as its summary. It skips handover and compaction and doesn't wait for plan limits to reset. | `arko_agents/src/task/mod.rs`, `arko_agents/src/handover.rs` | [Conversation handover](arko_agents-guide.md#conversation-handover) |
| `Task::user_turns`, `UserTurn` (`index`, `kind`, `text`, `images`), `UserTurnKind::{Prompt, Message, ContextUpdate}` | Returns the host's user messages in the current conversation without the runtime's environment details or reminder. | `arko_agents/src/task/cut_back.rs` | [Running tasks](arko_agents-guide.md#running-tasks) |
| `Task::cut_back(index)`, `Task::branch(index)` | Cuts the conversation back to just before a user turn and drops pending context with later messages. The task becomes `Completed` or, at `0`, `Pending`. A branch copies all or part of the conversation into a new task with its own ID and no usage. | `arko_agents/src/task/cut_back.rs` | [Running tasks](arko_agents-guide.md#running-tasks) |
| `Task::claude_code_entries`, `Task::claude_code_resume_at`, `Task::claude_code_fork_of` | The last Claude Code transcript entry for each message index, the entry to resume from after a cut, and the session a branch forks on first run. | `arko_agents/src/task/mod.rs` | [Running tasks](arko_agents-guide.md#running-tasks) |
| `TaskState::{Pending, InProgress, AwaitingToolApproval, AwaitingBatchToolApproval, AwaitingUserResponse, AwaitingErrorRecoveryApproval, Interrupted, Completed, Failed, Cancelled}`, `TaskState::{is_terminal, is_awaiting_approval}` | `Completed`, `Failed`, and `Cancelled` are terminal. In `Failed { reason, cause, error_kind }`, `cause` is `None` unless the host rejected an error-recovery pause. It then records the pause's `ErrorRecoveryCause` (`NonRetryable` for a request needing new credentials or a configuration change). `AwaitingErrorRecoveryApproval { error_message, cause, error_kind }` and `Failed` record the `arko_ai::ErrorKind` of the model request that ended recovery, or `None` without a classification. Examples include `Authentication` for a lost login and `ContextOverflow` for input over the model limit. | `arko_agents/src/task/mod.rs` | [Running tasks](arko_agents-guide.md#running-tasks) |
| `ErrorRecoveryCause::{Unknown, RetriesExhausted, NonRetryable, UnusableResponses, UsageLimit, Refusal, ToolError, Monitor, Middleware, BudgetExceeded}` | Why a task awaits error-recovery approval. Both runtimes report a pause as the state change that gives its cause, then `ErrorEncountered`. | `arko_agents/src/task/mod.rs` | [Running tasks](arko_agents-guide.md#running-tasks) |
| `ApprovalReason { tool_not_auto_approved, path_outside_workspace }`, `ApprovalReason::{is_unrecorded, describe}` | Why a call awaits approval. | `arko_agents/src/task/mod.rs` | [Approvals and workspace paths](arko_agents-guide.md#approvals-and-workspace-paths) |
| `PendingToolCallInfo { tool_call_id, tool_name, parameters, tool_description, approval_reason }` | One call of a batch awaiting approval. | `arko_agents/src/task/mod.rs` | [Approvals and workspace paths](arko_agents-guide.md#approvals-and-workspace-paths) |
| `DeferredToolError { message, tool_call_id, middleware_pause }`, `PlanUsageWindowMark { window, resets_at }` | Saved records of a pending tool-error pause and of the last plan-usage window reported. | `arko_agents/src/task/mod.rs` | [Persisted data (arko_agents)](#persisted-data-arko_agents) |
| `task::CANCELLED_BY_USER` | `"Task cancelled by user."`, the reason a `CancelTask` records. | `arko_agents/src/task/mod.rs` | [Runtime (arko_agents)](#runtime-arko_agents) |
| `Task::running_tool_calls`, `RunningToolCall { tool_call_id, call_id, tool_name, parameters, custom_output, message_to_agent, built_in, output, output_images }` | The runtime records each call before execution. On resumption it first resolves saved calls without results. Claude Code recovery keeps completed tool images in `output_images` (empty for older snapshots). | `arko_agents/src/task/mod.rs` | [Task snapshots and recovery](arko_agents-guide.md#task-snapshots-and-recovery) |
| `Task::parent`, `TaskParent { task_id, tool_call_id }` | The enclosing task and tool call. A host that runs tasks within calls records this for recovery. Examples include delegated agents and verifiers in arko_workflows. The runtime doesn't use it. | `arko_agents/src/task/mod.rs` | [Task snapshots and recovery](arko_agents-guide.md#task-snapshots-and-recovery) |

#### Map of refusals (arko_agents)

| Item | What it is | Code | Docs |
|---|---|---|---|
| `Task::resolve_refusal(changes)` | Applies changes to the refused input, all or none, and removes the refused turn. | `arko_agents/src/task/refusal.rs` | [Refusals](arko_agents-guide.md#refusals) |
| `RefusalResolution::{RephraseUserMessage, RemoveUserMessage, RemoveImages, RedactToolResults}` | One change to a refused input. | `arko_agents/src/task/refusal.rs` | [Refusals](arko_agents-guide.md#refusals) |
| `Task::refused_input`, `RefusedInput { messages }`, `RefusedMessage { message_index, runtime, runtime_text, tool_results, images }`, `RefusedToolResult { call_id, tool_name }` | The user messages after the last assistant turn that a refused turn answered. | `arko_agents/src/task/refusal.rs` | [Refusals](arko_agents-guide.md#refusals) |

#### Map of runtime and commands (arko_agents)

| Item | What it is | Code | Docs |
|---|---|---|---|
| `AgentRuntime::new(client)` | A runtime over an `Arc<arko_ai::LLMClient>`. | `arko_agents/src/runtime/mod.rs` | [Runtime (arko_agents)](#runtime-arko_agents) |
| `AgentRuntime::run_task(task, tool_registry, event_throttle_ms, simplified_tool_events, skill_prompt_context, interceptor_config, execution_middleware)` | Spawns the run. Returns the event receiver, the command sender, and a join handle that resolves to the task. | `arko_agents/src/runtime/mod.rs` | [Runtime (arko_agents)](#runtime-arko_agents) |
| `AgentRuntime::with_turn_context`, `TurnContextSource::turn_context`, `TurnContextSource::hold_request` | Supplies context before each model request and can hold the request. A hold pauses the task with `ErrorRecoveryCause::BudgetExceeded` regardless of the error policy. Requests proceed by default. | `arko_agents/src/runtime/turn_context.rs` | [Runtime (arko_agents)](#runtime-arko_agents) |
| `TurnContextSource::context_update`, `TurnContextSource::identify`, `TurnContextSource::wakes_calls`, `TurnContext` (`content`, `user_content`, `ids`, `user_ids`, `images`), `ContextImage` (`label`, `image`), `ContextImage::new` | `context_update` supplies context items with IDs and images after their labels. The default uses `turn_context` without IDs. `identify` can assign an ID to context from the command channel (none by default). Both sources feed `AgentEvent::ContextInjected`. `wakes_calls` controls whether an injection triggers `TaskContext::context_arrived`. It defaults to yes, except for workflow context notices. Most agents receive the user's `user_content` after `content`. During a turn, Claude Code receives update text in hooks (up to 9,500 bytes each). The text announces images that arrive with the next input. Claude Code receives `user_content` directly from the user at the next tool boundary, even if earlier context still awaits a hook. Include an introduction in `user_content` itself. User notes stay in order. | `arko_agents/src/runtime/turn_context.rs` | [Running tasks](arko_agents-guide.md#running-tasks) |
| `AgentRuntime::with_host_decisions`, `HostDecisions::{new, set, get}` | Disables timeouts on all waits in the run while `true`. | `arko_agents/src/runtime/mod.rs` | [Runtime (arko_agents)](#runtime-arko_agents) |
| `AgentRuntime::with_handover_threshold`, `HandoverThreshold::{new, set, get, with_each, with_most}` | Shared and per-run handover thresholds that can change while tasks run. | `arko_agents/src/handover.rs` | [Conversation handover (arko_agents)](#conversation-handover-arko_agents) |
| `AgentRuntime::with_background_jobs(manager)` (Unix and Windows), `WorkflowBuilder::background_jobs` | Tasks need a terminal manager to move calls to the background and receive notes about them. A workflow supplies it to each agent runtime and stops a subagent's background calls and monitors when its run ends. | `arko_agents/src/runtime/mod.rs`, `arko_workflows/src/workflow/mod.rs` | [Moving calls to the background](arko_agents-guide.md#moving-calls-to-the-background) |
| `AgentRuntime::with_stop_signal(signal)` | The host's `StopSignal` for the tasks' tool calls. It reaches each call as part of `TaskContext::stop`. Firing it changes nothing else. The default is a signal that never fires. | `arko_agents/src/runtime/mod.rs` | [Stopping tool calls (arko_agents)](#stopping-tool-calls-arko_agents) |
| `AgentRuntime::with_task_snapshots`, `TaskSnapshotSink::task_changed(task, durable)` (`arko_agents::snapshot`) | Receives task snapshots at safe points. A `durable` report waits for the save to finish. The runtime requests one before tool calls unless every call in the group is `ToolRecovery::Rerun` or a read-only Claude Code built-in. | `arko_agents/src/snapshot.rs`, `arko_agents/src/runtime/mod.rs` | [Task snapshots and recovery](arko_agents-guide.md#task-snapshots-and-recovery) |
| `ToolImageSink::tool_images(task_id, tool_call_id, tool_name, images)`, `ToolImageSink::tool_images_with_call_id(task_id, tool_call_id, provider_call_id, tool_name, images)`, `AgentRuntime::with_tool_image_sink`, `WorkflowBuilder::tool_image_sink` | Receives images once per tool call before filtering for the model. The key is the runtime ID used in events. `tool_images_with_call_id` also gets the provider ID (`ToolCall`'s `id`, Claude Code's `tool_use_id`, or `None` for a text call). Its default implementation calls `tool_images`, so implement just that method if you only need the runtime ID. Events contain no image bytes. | `arko_agents/src/tool/mod.rs`, `arko_workflows/src/workflow/mod.rs` | [Tool images (arko_agents)](#tool-images-arko_agents) |
| `UserCommand::{ApproveToolUse, RejectToolUse, SubmitBatchToolApprovals, SubmitUserResponse}`, `ToolApprovalDecision::{Approve, Reject}` | Answers to approval and question waits. An approval can carry `custom_tool_output` (used instead of running the tool) and `message_to_agent`. | `arko_agents/src/runtime/command.rs` | [Approvals and workspace paths](arko_agents-guide.md#approvals-and-workspace-paths) |
| `UserCommand::{ApproveErrorRecovery, ContinueAfterError, RejectErrorRecovery, ResolveRefusal}` | Answers to an error-recovery pause. | `arko_agents/src/runtime/command.rs` | [Runtime (arko_agents)](#runtime-arko_agents) |
| `UserCommand::{InjectContext, HostDeciding, RequestHandover, CancelTask, SuspendTask}` | Context updates, wait control, a handover, and stopping the run. | `arko_agents/src/runtime/command.rs` | [Runtime (arko_agents)](#runtime-arko_agents) |

#### Map of events (arko_agents)

| Item | What it is | Code | Docs |
|---|---|---|---|
| `AgentEvent::{TaskStateChanged, TaskStreamEnd}` | A state change. `TaskStreamEnd` is the last event of a run. | `arko_agents/src/runtime/event.rs` | [Running tasks](arko_agents-guide.md#running-tasks) |
| `AgentEvent::{AssistantResponseChunk, ReasoningChunk}` | Text and reasoning chunks. Claude Code emits them from partial messages without repeating them when the complete message arrives. | `arko_agents/src/runtime/event.rs` | [Runtime (arko_agents)](#runtime-arko_agents) |
| `AgentEvent::{ToolCallInitiated, ToolCallFormatted}` | A call announced, then parsed with its parameters. | `arko_agents/src/runtime/event.rs` | [Running tasks](arko_agents-guide.md#running-tasks) |
| `AgentEvent::{ToolParamName, ToolParamValueChunk, ToolParamEnd}` | Parameter-by-parameter parsing events, in output-based mode with `simplified_tool_events` off. | `arko_agents/src/runtime/event.rs` | [Runtime (arko_agents)](#runtime-arko_agents) |
| `AgentEvent::{ToolCallAwaitingApproval, BatchToolCallAwaitingApproval}` | The task waits for an approval. | `arko_agents/src/runtime/event.rs` | [Approvals and workspace paths](arko_agents-guide.md#approvals-and-workspace-paths) |
| `AgentEvent::{UserQuestionsAsked { questions, asked, wait }, QuestionsClosed { ids, why }}` | The agent asked or closed questions. A question with `wait` set pauses for an answer. | `arko_agents/src/runtime/event.rs` | [Questions](arko_agents-guide.md#questions) |
| `AgentEvent::MessageToUser { message, tool_call_id }` | A message to the user while the task continues. It comes from `message_user` or a plain-text reply with `text_reply_as_message` enabled. The latter has `None` for `tool_call_id`. | `arko_agents/src/runtime/event.rs` | [Tools](arko_agents-guide.md#tools) |
| `AgentEvent::{ToolResult, ToolResultIntercepted}` | A call's result, with its tool's `receipt` when it has one, and the replacement when an interceptor changed it. | `arko_agents/src/runtime/event.rs` | [Result interception and execution middleware](arko_agents-guide.md#result-interception-and-execution-middleware) |
| `AgentEvent::{ToolRejected, UnavailableToolAttempted}` | A call was rejected, stopped, or skipped, or the task can't run the tool. | `arko_agents/src/runtime/event.rs` | [Running tasks](arko_agents-guide.md#running-tasks) |
| `AgentEvent::{ErrorEncountered, RetryScheduled}` | An error and any scheduled retry. `requires_approval_to_retry` marks a pause. `error_kind` records the `arko_ai::ErrorKind` of a classified model request failure. Retry events include the attempt, delay, and elapsed time. Claude Code reports its own retries (`api_retry`). | `arko_agents/src/runtime/event.rs` | [Model-call recovery (arko_agents)](#model-call-recovery-arko_agents) |
| `AgentEvent::ServiceWarning { text }` | Claude Code's message about a failed model request. Display it as a warning separate from the reply. The task doesn't save it as a message. Show the subsequent `ErrorEncountered` and pause as state changes to avoid repeating the text. | `arko_agents/src/runtime/event.rs` | [Model-call recovery (arko_agents)](#model-call-recovery-arko_agents) |
| `AgentEvent::ToolResultShortened { call_id, tool_name, original_tokens, kept_tokens, reason }`, `ShortenReason::{Overflow, ResultCap, OverflowRecovery}` | Estimated sizes when a tool result was shortened for the conversation. The preceding `ToolResult` event contains the entire output. | `arko_agents/src/runtime/event.rs` | [Tool result size (arko_agents)](#tool-result-size-arko_agents) |
| `AgentEvent::UsageLimitReached` | A plan usage limit, with the reset time and the planned wait, when known. | `arko_agents/src/runtime/event.rs` | [Model-call recovery (arko_agents)](#model-call-recovery-arko_agents) |
| `AgentEvent::OutputTokenLimitReached` | A response ended at its output-token limit. | `arko_agents/src/runtime/event.rs` | [Model-call recovery (arko_agents)](#model-call-recovery-arko_agents) |
| `AgentEvent::{RefusalReceived, RefusedInput, RefusalFallback}` | A refusal, the input it answered, and the fallback model being asked. | `arko_agents/src/runtime/event.rs` | [Refusals (arko_agents)](#refusals-arko_agents) |
| `AgentEvent::{UsageReported, ModelCallUsageReported, PlanUsageReported, ModelRerouted}` | Usage after each model call. Plan usage when the provider reports it. A model served other than the one requested. | `arko_agents/src/runtime/event.rs` | [Monitoring (arko_agents)](#monitoring-arko_agents) |
| `AgentEvent::ModelRequestStarted { model, subagent, sizes, bytes_per_token, sent_at }`, `calibrated_bytes_per_token`, `DEFAULT_BYTES_PER_TOKEN` | The outgoing request's `RequestSizes`, bytes per token calibrated from previous requests in this task, and send time. Emitted before each attempt after credential refresh, or on Claude Code when the response starts. | `arko_agents/src/runtime/event.rs`, `arko_agents/src/runtime/result_budget.rs` | [Monitoring (arko_agents)](#monitoring-arko_agents) |
| `AgentEvent::StreamedOutputDiscarded { text_bytes, reasoning_bytes }` | A response failed after streaming started. Discard text and reasoning chunks since the conversation's latest `ModelRequestStarted`. Both runtimes emit this event before `ErrorEncountered` and `RetryScheduled`. Claude Code emits it on `api_retry` or when a stream ends prematurely. | `arko_agents/src/runtime/event.rs` | [Running tasks](arko_agents-guide.md#running-tasks) |
| `AgentEvent::ImagesUnavailable { reasons }`, `Task::settle_unavailable_images`, `Task::unavailable_images`, `arko_ai::Image::{unavailable, unavailable_reason}`, `image_store::MISSING_IMAGE_TYPE` | An image missing or damaged in the store loads as a placeholder with the reason. The task replaces it with `(image no longer available: REASON)` and drops it from pending images. It keeps the reasons until the run reports them at startup. Both runtimes handle unavailable images before any request. | `arko_agents/src/task/mod.rs`, `arko_ai/src/image_store.rs` | [Running tasks](arko_agents-guide.md#running-tasks) |
| `AgentEvent::{PlanUsageThresholdReached, CacheEfficiencyReported, CacheEfficiencyLow}` | Events of the opt-in monitors. | `arko_agents/src/runtime/event.rs` | [Monitoring (arko_agents)](#monitoring-arko_agents) |
| `AgentEvent::{HandoverRequested, ConversationHandedOver}` | The runtime requested a handover or replaced the conversation with the report. | `arko_agents/src/runtime/event.rs` | [Conversation handover (arko_agents)](#conversation-handover-arko_agents) |
| `AgentEvent::ConversationCompacted { input_tokens, compacted_tokens }` | Conversation size before and after Claude Code compaction. | `arko_agents/src/runtime/event.rs` | [Conversation handover (arko_agents)](#conversation-handover-arko_agents) |
| `AgentEvent::ContextInjected { ids, bytes }` | A context update reached the conversation. Includes the size and item IDs from the turn-context source and `TurnContextSource::identify`. | `arko_agents/src/runtime/event.rs` | [Running tasks](arko_agents-guide.md#running-tasks) |
| `AgentEvent::ConversationCutBack { message_index, removed_messages }`, `AgentEvent::Reconfigured { chat, tools }` | The host cut the conversation back or reconfigured the task. A workflow publishes them before the run's own events (`ContinueOptions::cut_back_to`, `reconfigure`). | `arko_agents/src/runtime/event.rs` | [Running tasks](arko_agents-guide.md#running-tasks) |

#### Map of tools (arko_agents)

| Item | What it is | Code | Docs |
|---|---|---|---|
| `Tool` (`definition`, `execute`) | The trait a tool implements. `execute` returns the result text or a `ToolError`. | `arko_agents/src/tool/mod.rs` | [Custom tools](arko_agents-guide.md#custom-tools) |
| `Tool::execute_with_output`, `ToolOutput { text, images, receipt }`, `ToolOutput::{text, with_receipt, admit_images, admit_images_within}`, `ToolImage { description, image }`, `ToolImage::{base64, decoded_len}`, `tool::MAX_TOOL_IMAGE_BYTES` | Returns a result with images. Defaults to `execute`. The runtime fits images with `arko_ai::Model::sendable_image`. It omits images it can't send or that exceed the per-request count and adds a notice to the text. `read_file` shows files up to `MAX_TOOL_IMAGE_BYTES` (5 MiB) as images. | `arko_agents/src/tool/mod.rs` | [Custom tools](arko_agents-guide.md#custom-tools) |
| `ToolReceipt::Edit(EditReceipt { hunks, truncated })`, `EditHunk { old_start, new_start, lines }`, `EditLine { change, text }`, `LineChange::{Kept, Removed, Added}`, `tool::EDIT_RECEIPT_{CONTEXT, LINES, BYTES, LINE_BYTES}` | A record for the host. `edit_file` returns a whole-line diff with 3 lines of context around each change. Limits are 400 lines and 64 KiB. `truncated` indicates omissions. | `arko_agents/src/tool/receipt.rs` | [Tools](arko_agents-guide.md#tools) |
| `Tool::{uses_host_timeout, interruptible, allow_result_interception}` | Controls the host time limit, stopping a call in progress, and result interception. Each defaults to `true`. | `arko_agents/src/tool/mod.rs` | [Tools (arko_agents)](#tools-arko_agents) |
| `Tool::{bind_runtime, reset_context, observe_context, name}` | A weak command sender for background tools. Callbacks that track what reached the conversation (no-ops by default). `name` is the definition's name. | `arko_agents/src/tool/mod.rs` | [Custom tools](arko_agents-guide.md#custom-tools) |
| `TaskContext { task_id, agent_name, initial_task_prompt, current_working_directory, tool_call_id, recovering, stop, moved, context_arrived, runs_in_claude_code, prompt_cache }`, `TaskContext::new(task_id, agent_name, initial_task_prompt, current_working_directory)`, `TaskContext::with_stop` | The task and call information passed to `execute`. Includes the runtime ID (`None` outside a call), whether the call is being rerun after interruption, the stop signal, and signals for moving to the background and receiving context. It also identifies Claude Code tasks and tracks the prompt cache. `new` leaves call fields unset, signals inactive, the Claude Code flag false, and the cache lifetime unknown. The type is `#[non_exhaustive]`, so use `new` outside the crate. | `arko_agents/src/tool/mod.rs` | [Custom tools](arko_agents-guide.md#custom-tools) |
| `PromptCacheWindow { lifetime, last_used }`, `PromptCacheWindow::{new, deadline, cap, lapses_at}` | `TaskContext::prompt_cache` holds the lifetime and the triggering request's `tokio::time::Instant` (`None` without a reliable timestamp). `deadline(start)` returns the latest end time for a wait. Waits on the same request share a deadline. `cap(start, wait)` shortens the wait to fit. A known lifetime without a timestamp allows no wait. An unknown lifetime or disabled caching allows 4 min 30 s from the start. An unrepresentable deadline returns `None` (unbounded). `lapses_at` gives the wall-clock expiry. `#[non_exhaustive]`. | `arko_agents/src/tool/prompt_cache.rs` | [Terminal tools](interactive-terminals.md#registering-the-tools) |
| `ContextSignal::{never, has_arrived, arrived, note_waits}`, `ContextSource::{new, signal, notify, set_note_waits}` | `TaskContext::context_arrived` and the source a host or test uses to signal it. A signal from `signal()` counts context received after its creation. The runtime also counts context received since the request that produced the call and unread user notes for Claude Code. `note_waits` checks for a pending note. | `arko_agents/src/tool/background.rs` | [Context that arrives while a call runs](arko_agents-guide.md#context-that-arrives-while-a-call-runs) |
| `Tool::background_mode`, `ToolBackground::{Never, Detach, Own}` | How a running call can move to the background. `Never` by default. A `Detach` call's future goes on as a job of the runtime's terminal manager, and its result comes as a note. An `Own` tool watches `TaskContext::moved` and moves itself (or ends a wait). `McpTool` and command-template tools are `Detach`. `#[non_exhaustive]`. | `arko_agents/src/tool/background.rs`, `arko_agents/src/tool/mod.rs` | [Moving calls to the background](arko_agents-guide.md#moving-calls-to-the-background) |
| `MoveSignal::{never, is_moved, moved}`, `MoveSource::{new, signal, fire, is_moved}` | The signal of `TaskContext::moved`, and the source a host or a test fires it with. | `arko_agents/src/tool/background.rs` | [Moving calls to the background](arko_agents-guide.md#moving-calls-to-the-background) |
| `StopSignal::{never, is_stopping, reason, stopping}`, `StopSource::{new, signal, stop, is_stopped}` (`arko_agents::stop`) | Whether a task is being stopped, for a tool to observe, and the source a host fires it with. `TaskContext::stop` fires on `CancelTask` or `SuspendTask` while the call runs, or when the host's signal fires (a workflow's wrap-up). | `arko_agents/src/stop.rs` | [Stopping tool calls (arko_agents)](#stopping-tool-calls-arko_agents) |
| `StopAwareCommand::{new, stop_file, grace, terminate_grace, command_mut, output, status}`, `StopAwareOutput { status, stdout, stderr, stopped }`, `ChildStop::{Exited, Terminated, Killed}`, `STOP_FILE_ENV` (`ARKO_STOP_FILE`), `DEFAULT_STOP_GRACE` (10 s), `DEFAULT_TERMINATE_GRACE` (5 s), `kill_stop_aware_commands()` | Stops a child cooperatively. First it creates the file named by `ARKO_STOP_FILE`. On Unix it then sends `SIGTERM` to the process group. Finally it kills the child. Dropping the call kills it immediately. A host exiting without unwinding can use `kill_stop_aware_commands` to kill all such child process groups in this process. | `arko_agents/src/stop.rs` | [Stopping tool calls (arko_agents)](#stopping-tool-calls-arko_agents) |
| `Tool::recovery_mode`, `Tool::recovery_mode_for`, `ToolRecovery::{InDoubt, Rerun, Resume}` | How to handle a call interrupted when the task stopped. `recovery_mode` defaults to `InDoubt`. `recovery_mode_for` can vary by arguments and defaults to `recovery_mode`. | `arko_agents/src/tool/mod.rs` | [Task snapshots and recovery](arko_agents-guide.md#task-snapshots-and-recovery) |
| `Tool::parallel_safe_for` | Whether one call, by its arguments, runs beside other parallel-safe calls. `None` by default, leaving it to the definition. A per-tool override still wins. | `arko_agents/src/tool/mod.rs` | [Tools (arko_agents)](#tools-arko_agents) |
| `ToolDefinition { name, description, output_based_example, parameters, parallel_safe, read_only, tool_type_details, raw_json_schema_override }` | A tool's name, description, and parameters as offered to the model. `read_only` defaults to `false` when missing from JSON. Claude Code receives it as `readOnlyHint`. | `arko_agents/src/tool/definition.rs` | [Tools (arko_agents)](#tools-arko_agents) |
| `ToolDefinition::{load_from_path, save_to_path, validate_params, coerce_text_arguments, to_json_schema, to_arko_ai_tool_definition}` | File load and save. An argument check the runtime doesn't call. Boolean and integer conversion for output-based calls. The JSON Schema and arko_ai definition sent to the model. | `arko_agents/src/tool/definition.rs` | [Custom tools](arko_agents-guide.md#custom-tools) |
| `ToolParameterDefinition { name, description, param_type, required, is_path, flag, default_value }`, `ToolParameterType::{String, Bool, Integer}`, `definition::integer_argument` | One tool parameter. `is_path` marks paths for workspace checks. End-user command tools use `flag` and `default_value`. An `Integer` maps to `integer` in JSON Schema. `integer_argument` also accepts text for output-based calls and older saved conversations. For output-based calls, `coerce_text_arguments` converts `true` and `false` for `Bool` and whole numbers for `Integer` to JSON values. | `arko_agents/src/tool/definition.rs` | [Approvals and workspace paths](arko_agents-guide.md#approvals-and-workspace-paths) |
| `ToolTypeDetails::{BuiltIn, DeveloperDefined, EndUserDefined { command_template }}` | The tool's kind. `EndUserDefined` runs a command. | `arko_agents/src/tool/types.rs` | [Custom tools](arko_agents-guide.md#custom-tools) |
| `ToolRegistry::new`, `ToolRegistry::default` | A registry with nine built-in tools. | `arko_agents/src/tool/registry.rs` | [Tools (arko_agents)](#tools-arko_agents) |
| `ToolRegistry::register` | Adds or replaces a tool by name. A `complete_task` that isn't `BuiltIn` is refused with a warning. | `arko_agents/src/tool/registry.rs` | [Custom tools](arko_agents-guide.md#custom-tools) |
| `ToolRegistry::{get, list_tool_names, list_tool_definitions, restricted_to}` | Lookups. `restricted_to` copies only the named tools, as the runtime does for the offered tools. | `arko_agents/src/tool/registry.rs` | [Tools](arko_agents-guide.md#tools) |
| `ToolRegistry::load_end_user_tool` | Registers an `EndUserDefined` definition as a command tool. | `arko_agents/src/tool/registry.rs` | [Tools (arko_agents)](#tools-arko_agents) |
| `ToolError::{ParameterValidation, MissingParameter, ExecutionFailed, Configuration, PathAccessRejected, ShellCommandFailed, ShellCommandTemplate, TimedOut, Io}` | A tool failure. Its text goes into the call's error result. | `arko_agents/src/tool/error.rs` | [Tool errors](arko_agents-guide.md#tool-errors) |

#### Map of result interception and execution middleware (arko_agents)

| Item | What it is | Code | Docs |
|---|---|---|---|
| `InterceptorConfig { interceptor, failure_policy }` | An interceptor and its failure policy, passed to `run_task`. | `arko_agents/src/tool/interceptor.rs` | [Result interception and execution middleware](arko_agents-guide.md#result-interception-and-execution-middleware) |
| `ToolResultInterceptor::intercept`, `InterceptedResult::{Unchanged, Replaced}` | A trait that may replace a result's text before it enters the conversation. | `arko_agents/src/tool/interceptor.rs` | [Result interception and execution middleware](arko_agents-guide.md#result-interception-and-execution-middleware) |
| `InterceptionFailurePolicy::{UseRawResult, RetryThenUseRawResult, InformAgent, RetryThenInformAgent}`, `InterceptionFailurePolicy::{max_attempts, informs_agent}` | What an interceptor error does. The raw result is used, with a note under the `InformAgent` variants. | `arko_agents/src/tool/interceptor.rs` | [Tools (arko_agents)](#tools-arko_agents) |
| `ToolExecutionMiddleware::{before, after}` | A trait called around every tool execution. | `arko_agents/src/tool/middleware.rs` | [Result interception and execution middleware](arko_agents-guide.md#result-interception-and-execution-middleware) |
| `ToolExecutionDecision::{Continue, Reject, FailTask, CancelTask, PauseTask}` | The decision `before` returns. | `arko_agents/src/tool/middleware.rs` | [Result interception and execution middleware](arko_agents-guide.md#result-interception-and-execution-middleware) |
| `ToolExecutionOutcome::{Success, Error, CallerProvided}` | What `after` receives. | `arko_agents/src/tool/middleware.rs` | [Result interception and execution middleware](arko_agents-guide.md#result-interception-and-execution-middleware) |
| `ToolExecutionContext { task_id, agent_name, initial_task_prompt, current_working_directory }`, `ToolCallContext { tool_call_id, tool_name, parameters }` | The task and the call the middleware sees. | `arko_agents/src/tool/middleware.rs` | [Result interception and execution middleware](arko_agents-guide.md#result-interception-and-execution-middleware) |

#### Map of built-in tools (arko_agents)

| Item | What it is | Code | Docs |
|---|---|---|---|
| `complete_task`, `builtins::{CompleteTaskTool, COMPLETE_TASK_TOOL_NAME}`, `builtins::complete_task::COMPLETE_TASK_SUMMARY_PARAM_NAME`, `CompleteTaskTool::default_summary_description` | Ends the task as `Completed { summary }`. Offered even if unlisted unless a text reply ends the task. | `arko_agents/src/tool/builtins/complete_task.rs` | [Tools](arko_agents-guide.md#tools) |
| `ask_user`, `builtins::{AskUserTool, ASK_USER_TOOL_NAME}`, `builtins::ask_user::{ASK_USER_QUESTIONS_PARAM_NAME, ASK_USER_WAIT_PARAM_NAME}` | Numbers its questions and puts the task in `AwaitingUserResponse`, or with `async_questions` and `wait: false` returns at once. Runs without approval by default. | `arko_agents/src/tool/builtins/ask_user.rs` | [Questions](arko_agents-guide.md#questions) |
| `close_questions`, `builtins::{CloseQuestionsTool, CLOSE_QUESTIONS_TOOL_NAME}` | Closes questions the task asked. Runs without approval by default. | `arko_agents/src/tool/builtins/close_questions.rs` | [Questions](arko_agents-guide.md#questions) |
| `questions::{Question, AskedQuestion, QuestionLog, Answer, QuestionAnswer, Answers, parse_questions, questions_text, answer_note, dismissed_note, message_answers, still_open, open_section, excerpt, EXCERPT_CHARS}`, `Task::questions`, `AgentToolConfig::async_questions`, `HandoverHook::open_questions` | The questions' types, the task's log, and the texts of their notes. | `arko_agents/src/questions.rs` | [Questions](arko_agents-guide.md#questions) |
| `message_user`, `builtins::{MessageUserTool, MESSAGE_USER_TOOL_NAME}`, `builtins::message_user::{MESSAGE_USER_MESSAGE_PARAM_NAME, MESSAGE_USER_RESULT}` | Sends `message` to the host as `AgentEvent::MessageToUser` without waiting or changing task state. Parallel-safe. Registering a host tool under the same name replaces the built-in. Those calls emit no `MessageToUser`. | `arko_agents/src/tool/builtins/message_user.rs` | [Tools](arko_agents-guide.md#tools) |
| `read_file`, `builtins::{ReadFileTool, READ_FILE_TOOL_NAME}`, `builtins::read_file::{offered_definition, TERMINAL_HINT, LINE_RANGES_HINT, START_LINE_PARAM_NAME, END_LINE_PARAM_NAME}` | Returns numbered UTF-8 lines (`1 \| …`) or an image for files with PNG, JPEG, GIF, or WebP signatures. Images over 5 MiB return a size notice. With `AgentToolConfig::read_file_line_ranges`, `start_line` and `end_line` restrict the lines returned. Offering terminal tools adds `TERMINAL_HINT` to the description. Parallel-safe. | `arko_agents/src/tool/builtins/read_file.rs` | [Tool result size (arko_agents)](#tool-result-size-arko_agents) |
| `write_file`, `builtins::{WriteFileTool, WRITE_FILE_TOOL_NAME}`, `builtins::write_file::{offered_definition, APPLY_DIFF_HINT, EDIT_FILE_HINT}` | Writes `content` to `path` and creates parent directories. Offering `apply_diff` adds `APPLY_DIFF_HINT` to the description. Otherwise, offering `edit_file` adds `EDIT_FILE_HINT`. | `arko_agents/src/tool/builtins/write_file.rs` | [Tools (arko_agents)](#tools-arko_agents) |
| `edit_file`, `builtins::{EditFileTool, EDIT_FILE_TOOL_NAME}` | Replaces `old_string` with `new_string` in an existing file. Requires one exact match unless `replace_all` requests every occurrence. In CRLF files the tool converts `\n` in both strings to `\r\n` first. A missing or ambiguous match or any other error leaves the file unchanged. The tool writes once and preserves everything outside the match, including a byte-order mark or final newline. The result identifies the changed lines and shows two lines of context on each side. | `arko_agents/src/tool/builtins/edit_file.rs` | [Tools (arko_agents)](#tools-arko_agents) |
| `apply_diff`, `builtins::{ApplyDiffTool, APPLY_DIFF_TOOL_NAME}` | Applies all SEARCH/REPLACE blocks to an existing file or none. Each block must match whole lines exactly. Takes `path`, `diff`, and `replace_all`. Returns a `ToolReceipt::Edit` for all blocks. | `arko_agents/src/tool/builtins/apply_diff.rs` | [Tools (arko_agents)](#tools-arko_agents) |
| `list_files`, `builtins::{ListFilesTool, LIST_FILES_TOOL_NAME}` | Lists a directory's tree at every depth, honouring ignore files. Parallel-safe. Results never intercepted. | `arko_agents/src/tool/builtins/list_files.rs` | [Tools (arko_agents)](#tools-arko_agents) |
| `load_skill`, `LoadSkillTool`, `LoadSkillTool::new(config, workspace)`, `LOAD_SKILL_TOOL_NAME` | Reads the skill sources on each call and returns an on-demand skill or one of its resources. Registered by `SkillManager`. Parallel-safe. | `arko_agents/src/skill/load_skill.rs` | [Skills](arko_agents-guide.md#skills) |

#### Map of output-based parsing and prompts (arko_agents)

| Item | What it is | Code | Docs |
|---|---|---|---|
| `ToolParsingConfig { tag_open, tag_close, batched_tool_call_tag, escape_prefix }`, `parsing::{DEFAULT_TAG_OPEN, DEFAULT_TAG_CLOSE, DEFAULT_BATCHED_TOOL_CALL_TAG, DEFAULT_ESCAPE_PREFIX}` | Tag syntax of output-based calls. The defaults are `<`, `>`, `batched_tool_call`, and `!!--!!`. | `arko_agents/src/parsing/mod.rs` | [AgentConfig (arko_agents)](#agentconfig-arko_agents) |
| `strip_output_based_only_blocks`, `parsing::remove_output_based_only_markers` | Remove `{{#output_based_only}}…{{/output_based_only}}` blocks (native mode), or only the markers (output-based mode). | `arko_agents/src/parsing/mod.rs` | [Agent configuration](arko_agents-guide.md#agent-configuration) |
| `ToolCallParser::{new, ingest_chunk, finalize}`, `RawParserEvent::{Text, ToolCallStart, ParamName, ParamValueChunk, ParamEnd, ToolCallEnd, BatchedToolCallStart, BatchedToolCallEnd, Error}` | The streaming parser of output-based calls. | `arko_agents/src/parsing/mod.rs` | [Tool calling modes](arko_agents-guide.md#tool-calling-modes) |
| `assemble_tool_calls`, `ToolCallGroup::{Single, Batch}`, `ParsedToolCall { name, parameters }`, `ToolAssemblyError` (12 variants) | Builds call groups from parser events. | `arko_agents/src/parsing/mod.rs` | [Tool calling modes](arko_agents-guide.md#tool-calling-modes) |
| `parsing::PromptBuilder::{new, build_system_prompt, format_initial_task_prompt, augment_user_message_with_env_details_and_reminder, text_beside_tool_results, format_tool_result_as_user_message, format_tool_rejection_as_user_message, format_tool_execution_error_as_user_message, format_user_response_as_user_message}` | Builds the system prompt and the user messages the runtime sends. | `arko_agents/src/parsing/prompt_builder.rs` | [Environment details and reminders (arko_agents)](#environment-details-and-reminders-arko_agents) |

#### Map of skills (arko_agents)

| Item | What it is | Code | Docs |
|---|---|---|---|
| `SkillsConfig { workspace_source, global_sources, embedded, embedded_auto_load, on_invalid_skill, load_skill_interception, model_names, subagent, only, offer_when_empty }`, `SkillsConfig::default()` | Skill sources, invalid-skill policy, automatic loading of embedded skills, and model, worker, and list filters. The configuration saves `embedded_auto_load` names but omits the embedded skills themselves. Intercepting `load_skill` results is optional. `Default` includes no skills. Use `..Default::default()` for the remaining fields. | `arko_agents/src/skill/config.rs` | [Skills, MCP, and terminals (arko_agents)](#skills-mcp-and-terminals-arko_agents) |
| `skill::EmbeddedSkill { name, content }`, `EmbeddedSkill::new(name, content)` | An in-memory skill containing its full `SKILL.md` text without resources. The type is `#[non_exhaustive]`, so use `new` outside the crate. | `arko_agents/src/skill/config.rs` | [Skills](arko_agents-guide.md#skills) |
| `SkillSource { path, include, exclude, optional }`, `InvalidSkillPolicy::{Warn, Error}` | A skills directory with name filters. A missing directory is allowed when `optional` is set. Choose whether to skip invalid skills or fail. | `arko_agents/src/skill/config.rs` | [Skills, MCP, and terminals (arko_agents)](#skills-mcp-and-terminals-arko_agents) |
| `SkillManager::load(config, workspace_root)` | Loads directories containing `SKILL.md`, `.skill` ZIP bundles, and individual Markdown files except `README.md`. | `arko_agents/src/skill/mod.rs` | [Skills](arko_agents-guide.md#skills) |
| `SkillManager::setup(registry, agent_config)` | Registers and offers `load_skill` with auto-approval if there are on-demand skills or `offer_when_empty` is set. Returns the `SkillPromptContext`. | `arko_agents/src/skill/mod.rs` | [Skills, MCP, and terminals (arko_agents)](#skills-mcp-and-terminals-arko_agents) |
| `SkillManager::{create_tool, register_tool, tool_name, prompt_context, has_on_demand_skills, has_auto_loaded_skills, total_skill_count}` | The steps `setup` combines, and counts. | `arko_agents/src/skill/mod.rs` | [Skills](arko_agents-guide.md#skills) |
| `SkillPromptContext { on_demand_skills, auto_loaded_skills }`, `SkillSummary { name, description }`, `AutoLoadedSkillContent { name, content }` | What the system prompt lists (on-demand skills) and includes (auto-loaded skills). Passed to `run_task`. | `arko_agents/src/skill/types.rs` | [Skills](arko_agents-guide.md#skills) |
| `skill::scan(config, workspace_root)`, `skill::SkillScan { path, embedded, name, description, auto_load, models, workers, listed, skipped }` | Lists every configured skill file, folder, and embedded skill with its loaded name or the reason it was skipped. `embedded` skills appear last with an empty `path`. When a folder skill takes precedence, `skipped` gives its path. | `arko_agents/src/skill/mod.rs`, `arko_agents/src/skill/types.rs` | [Skills](arko_agents-guide.md#skills) |
| `skill::LoadedSkill { name, original_name, description, auto_load, models, workers, content, resources, source_label }`, `skill::types::SkillFrontmatter { name, description, auto_load, models, workers, extra }` | A loaded skill and its parsed front matter. Both are `#[non_exhaustive]`, like `SkillScan`. | `arko_agents/src/skill/types.rs` | [Skills](arko_agents-guide.md#skills) |
| `skill::SkillLoadError::{MissingFrontmatter, MalformedFrontmatter, FrontmatterParseError, MissingRequiredField, Io, ZipError, MissingSkillMd, NotASkill}` | Why a skill is invalid. Returned in `ArkoAgentsError::Skill` under `InvalidSkillPolicy::Error`. | `arko_agents/src/skill/types.rs` | [Skills](arko_agents-guide.md#skills) |
| `skill::models_match(patterns, names)` | Matches `models` patterns against entire model names without regard to case. Patterns accept `*` and `?` and match only names of their own kind (`cc:`, `openrouter:`, or plain). An empty pattern list matches every model. | `arko_agents/src/skill/matcher.rs` | [Skills](arko_agents-guide.md#skills) |
| `skill::read_candidate(path)`, `skill::read_bundle(bytes)`, `skill::unpack_bundle(bytes, dest)` | Checks a skill folder, a `.md` file, or a `.skill` or `.zip` bundle as the loader would before a host saves it. `unpack_bundle` writes all files or none to a new folder `dest` without executable bits. It rejects absolute paths, `..`, links, non-UTF-8 `.md` files, and local headers inconsistent with the central directory. Bundles may contain at most 1,000 files and 16 MB of unpacked data. | `arko_agents/src/skill/candidate.rs` | [Skills](arko_agents-guide.md#skills) |

#### Map of MCP (arko_agents)

| Item | What it is | Code | Docs |
|---|---|---|---|
| `McpConfig { mcp_servers }`, `McpConfig::load_from_path`, `McpServerConfig { name, command, args, env, workers, shared, description, expanded }`, `McpServerConfig::{new, with_args, with_env, with_expanded}` | The server list (JSON key `mcpServers`). Each entry specifies a command to start a server. `workers` defaults to `true` and grants workers access through `mcp`. Set `shared` (default `false`) to share one server process across all hubs in the host process. `servers` shows `description`. The unsaved `expanded` field tracks variables expanded by the host so logs can show `${VAR}` instead of the value. `#[non_exhaustive]`. | `arko_agents/src/mcp/config.rs` | [Skills, MCP, and terminals (arko_agents)](#skills-mcp-and-terminals-arko_agents) |
| `McpHub::{new, start_all, start, stop, add, remove, servers, config, tools, listed_tools, call, direct_tools, worker_direct_tools, shutdown}`, `mcp::DEFAULT_START_TIMEOUT` | Starts, stops, adds, and removes servers during a session. `tools` queries the server each time. `call` starts it if needed. `direct_tools(access)` exposes one tool per server tool through the hub for runs allowed by `access`. `worker_direct_tools(access)` also excludes servers with `workers: false`. | `arko_agents/src/mcp/hub.rs` | [The MCP hub and the mcp tool](arko_agents-guide.md#the-mcp-hub-and-the-mcp-tool) |
| `mcp::ServerFacts { name, state, tools, instructions, description, workers, shared }`, `mcp::ServerState::{Starting, Running, Stopped, Failed}`, `mcp::McpToolInfo { name, description, input_schema, read_only }`, `mcp::direct_tool_name` | Server metadata from the hub, tool metadata from the server, and direct tool names in the form `mcp__<server>__<tool>`. Names are sanitized and shortened to 64 characters with a hash. `#[non_exhaustive]`. | `arko_agents/src/mcp/hub.rs` | [The MCP hub and the mcp tool](arko_agents-guide.md#the-mcp-hub-and-the-mcp-tool) |
| `McpBridgeTool::{lead, worker, with_note}`, `mcp::MCP_TOOL_NAME` | The main agent can use `mcp` for `servers`, `tools`, `call`, `start`, `stop`, `add`, and `remove`. Workers can use the first four. | `arko_agents/src/mcp/bridge.rs` | [The MCP hub and the mcp tool](arko_agents-guide.md#the-mcp-hub-and-the-mcp-tool) |
| `McpAccess::servers_for`, `mcp::AllServers`, `McpChanges::{add, remove}`, `mcp::AddServer`, `mcp::McpScope::{Project, User}` | The servers a run reaches (`None` for all), and the host's side of adding and removing a server. | `arko_agents/src/mcp/bridge.rs` | [The MCP hub and the mcp tool](arko_agents-guide.md#the-mcp-hub-and-the-mcp-tool) |
| `McpManager::from_config` | Spawns each server, completes the MCP handshake, and lists its tools. On a failure it stops the servers already started and returns `ArkoAgentsError::Runtime`. | `arko_agents/src/mcp/manager.rs` | [MCP servers](arko_agents-guide.md#mcp-servers) |
| `McpManager::{register_tools, tool_names, tools}` | Registers tools, returns the names to add to `available_tool_names`, or returns the tools themselves. | `arko_agents/src/mcp/manager.rs` | [Skills, MCP, and terminals (arko_agents)](#skills-mcp-and-terminals-arko_agents) |
| `McpManager::shutdown` | Closes each connection, gives each server 3 seconds to exit, then kills it and the programs it started. Dropping the manager kills them at once. Each server runs in its own process group (a job object on Windows). | `arko_agents/src/mcp/manager.rs` | [MCP servers](arko_agents-guide.md#mcp-servers) |
| `kill_mcp_servers()` | On Unix, kills the process groups of all MCP servers in the process, including servers still starting. Prevents new starts. Call before `std::process::exit`. On Windows the job objects end the servers and this function does nothing. `stop_on_signals` calls it on the third signal. | `arko_agents/src/mcp/connection.rs` | [MCP servers](arko_agents-guide.md#mcp-servers) |
| `mcp::McpTool`, `McpTool::{new, server_name, remote_tool_name}` | An MCP server's tool as a `Tool` named `mcp__<server>__<tool>`. Image blocks and embedded image resources become result images. Embedded text is included, and unsupported media gets a text description. A call dropped before the server answers cancels its request (`notifications/cancelled`). | `arko_agents/src/mcp/tool.rs` | [MCP servers](arko_agents-guide.md#mcp-servers) |

#### Map of interactive terminals (arko_agents)

| Item | What it is | Code | Docs |
|---|---|---|---|
| `terminal::TerminalConfig { directory, shell, shell_args, output_buffer_bytes, max_log_bytes, excerpt_bytes, prompt_quiet_ms, prompt_rules, default_timeout, quiet_terminal_environment, command_guard, oom_score_adj, memory_max_bytes }`, `TerminalConfig::{new, with_oom_score_adj, with_memory_max_bytes}` | The terminal manager's settings. | `arko_agents/src/terminal/mod.rs` | [Configuration](interactive-terminals.md#configuration) |
| `terminal::CommandGuard { allow_outside_workspace, allowed_paths, dangerously_allow_all_commands, rules }`, `CommandGuard::check(command, dialect, working_directory)`, `terminal::CommandRefusal { message, target, protected }`, `terminal::ShellDialect::{Posix, Cmd, PowerShell}`, `ShellDialect::from_shell(program)`, `TerminalError::Refused` | Rejects commands that would delete, move, overwrite, or reformat protected paths or paths outside the working directory. Also enforces command rules. | `arko_agents/src/terminal/guard/mod.rs` | [Command guard](interactive-terminals.md#command-guard) |
| `terminal::CommandRule { action, pattern, within, reason }`, `CommandRule::{allow, deny}(pattern)`, `CommandRule::within(directory)`, `CommandRule::because(reason)`, `terminal::RuleAction::{Allow, Deny}` | A rule allowing or rejecting programs and arguments. The guard checks every command on the line against patterns like `git log *` and `cargo * publish *`. A rule can apply to one directory only. | `arko_agents/src/terminal/guard/rules.rs` | [Command rules](interactive-terminals.md#command-rules) |
| `terminal::QUIET_TERMINAL_ENVIRONMENT`, `terminal::QUIET_TERMINAL_LOCALE` | PTY jobs get `TERM=dumb`, `NO_COLOR=1`, `PAGER=cat`, and `GIT_PAGER=cat`. The manager sets `LANG`, `LC_CTYPE`, and `LC_ALL` to `C.UTF-8` (`en_US.UTF-8` on macOS). | `arko_agents/src/terminal/mod.rs` | [Configuration](interactive-terminals.md#configuration) |
| `terminal::PromptRule { name, pattern }` | A named regular expression marking a possible input prompt. | `arko_agents/src/terminal/detection.rs` | [Input requests](interactive-terminals.md#input-requests) |
| `terminal::TerminalManager::new(config)` | Checks the limits, creates and locks the directory, and loads saved job records. | `arko_agents/src/terminal/mod.rs` | [Registering the tools](interactive-terminals.md#registering-the-tools) |
| `TerminalManager::register_tools`, `terminal::TerminalTool::{all, NAMES}` | Registers `terminal_start`, `terminal_status`, `terminal_input`, `terminal_control`, and the monitor tools (`MonitorTool`). Registration alone doesn't offer them. | `arko_agents/src/terminal/tools.rs` | [Registering the tools](interactive-terminals.md#registering-the-tools) |
| `TerminalManager::bind_runtime(owner, sender)` | Sends a task's job notices to it as `InjectContext`. `run_task` binds offered terminal tools itself. | `arko_agents/src/terminal/mod.rs` | [Notifications and lifecycle](interactive-terminals.md#notifications-and-lifecycle) |
| `TerminalManager::{start, status, input, cancel, wait, forget}`, `terminal::StartOptions { terminal, detect_prompts, timeout }` | The job operations behind the tools. `StartOptions::default()` is a PTY with prompt detection and no deadline. | `arko_agents/src/terminal/mod.rs` | [Registering the tools](interactive-terminals.md#registering-the-tools) |
| `TerminalManager::{set_allow_outside_workspace, allows_outside_workspace}` | Changes and reads the command guard's `allow_outside_workspace` while the manager runs. A change applies from the next command or input text. | `arko_agents/src/terminal/mod.rs` | [Command guard](interactive-terminals.md#command-guard) |
| `TerminalManager::shutdown` | Refuses new starts, cancels jobs, and waits up to 3 seconds (4 for a moved call). Releases the directory for immediate reuse. Jobs still shutting down skip saving a record once another manager opens the directory. The next open lists the interrupted background jobs (`interrupted_at_open`). | `arko_agents/src/terminal/mod.rs` | [Notifications and lifecycle](interactive-terminals.md#notifications-and-lifecycle) |
| `kill_terminal_jobs()` | On Unix, kills the process groups of all active terminal jobs and monitor checks before `std::process::exit`. On Windows each job's Job Object ends descendants on exit and this function does nothing. `stop_on_signals` calls it on the third signal. | `arko_agents/src/terminal/mod.rs` | [Notifications and lifecycle](interactive-terminals.md#notifications-and-lifecycle) |
| `StartOptions { held, shell_args, label }`, `TerminalManager::{release, subscribe_finished, background_jobs, close}`, `terminal::BackgroundJob { owner, job_id, command, started }`, `terminal::JobFinished { owner, job_id, state }` | The host can wait for held jobs, move them to the background, list background jobs, and subscribe to completion events. `close` allows the host to exit unless a running job lacks the user's consent to stop. | `arko_agents/src/terminal/mod.rs` | [Held jobs](interactive-terminals.md#held-jobs) |
| `TerminalManager::{jobs, has_news, has_alerts, stop_for_user, interrupted_at_open}`, `terminal::JobInfo { owner, job_id, label, started, kind, tool_call_id }`, `terminal::JobKind::{Command, Call { tool_name }, Monitor(MonitorInfo)}` | Lists running background jobs with their commands or tools and originating calls. `has_news` checks for pending updates or monitor news for an owner. `has_alerts` checks for news that should wake an idle agent. `subscribe_finished` excludes user stops. `interrupted_at_open` lists jobs the previous process left running or stopped at shutdown, for one open only. `JobInfo` and `JobKind` are `#[non_exhaustive]`. | `arko_agents/src/terminal/calls.rs` | [Held jobs](interactive-terminals.md#held-jobs) |
| `TerminalManager::{hold_call, foreground_calls, watch_foreground_calls, move_to_background, set_background_after, background_after}`, `terminal::HeldCall::{signal, is_moved, moved, started}`, `terminal::ForegroundCall { owner, tool_call_id, tool_name, label, started }` | Tracks foreground calls eligible to move to the background and moves them. `background_after` defaults to `None` (never). `ForegroundCall` is `#[non_exhaustive]`. | `arko_agents/src/terminal/calls.rs` | [Moved tool calls](interactive-terminals.md#moved-tool-calls) |
| `TerminalManager::{adopt_call, stop_owner_watchers}`, `terminal::CallOutput { text, is_error, images }`, `CallOutput::{text, error, with_images}`, `terminal::CALL_NOTE_CHARS` (30,000), `terminal::IN_THE_BACKGROUND` | A moved call finishes as a job. The owner gets a result note limited to `CALL_NOTE_CHARS`. Images go in the job directory. The job gives the call 3 seconds after a stop. `stop_owner_watchers` stops the owner's moved calls and monitors when its run ends. `IN_THE_BACKGROUND` prefixes the moved call's result. `CallOutput` is `#[non_exhaustive]`. | `arko_agents/src/terminal/calls.rs` | [Moved tool calls](interactive-terminals.md#moved-tool-calls) |
| `TerminalManager::start_monitor(context, command, options)`, `terminal::MonitorOptions { trigger, expires_in, label, once, lifetime }`, `MonitorOptions::{lines, check, with_expiry, with_label, once, with_lifetime}`, `terminal::MonitorLifetime::{Timed, WhileWorkersRun}`, `terminal::MonitorTrigger::{Lines { pattern }, Check { every_seconds, when }}`, `MonitorTrigger::watching`, `terminal::CheckChange::{Success, Failure, Change, Output}`, `CheckChange::from_name`, `terminal::MonitorStarted { job_id, expires_at, summary }`, `terminal::MonitorInfo { trigger, expires_at, alerts, once, lifetime }` | Watches matching output lines or changes in a check run every 10 to 600 seconds. The owner receives alerts as notes. Starting returns the tool's text with output so far or the first check result. `once` stops after one alert. `WhileWorkersRun` extends the monitor past expiry while the owner's workers run. All types are `#[non_exhaustive]`. | `arko_agents/src/terminal/monitor.rs`, `arko_agents/src/terminal/checks.rs` | [Monitors](interactive-terminals.md#monitors) |
| `TerminalManager::add_worker_liveness(Weak<dyn WorkerLiveness>)`, `terminal::WorkerLiveness::{has_running_workers, changes}`, `terminal::WORKERS_RECHECK` (1 minute) | Registers a weak reference to a worker status provider. A monitor stays active while any provider the host still holds reports running workers for the owner. `monitor_start` offers `lasts` only while a provider is available. Each workflow with subagents and `WorkflowBuilder::background_jobs` registers its own provider for the workflow's lifetime. | `arko_agents/src/terminal/monitor.rs` | [Monitors](interactive-terminals.md#monitors) |
| `TerminalManager::{subscribe_alerts, rearm}`, `terminal::JobAlert { owner, job_id, kind }`, `terminal::AlertKind::{Lines, Check, EndsSoon}`, `terminal::note_wakes(note)` | Subscribes to monitor alerts that no runtime received and that should wake the owner. Each owner gets at most one alert per minute. `note_wakes` checks whether a pending note should wake an idle agent. `rearm` extends a monitor by up to 30 minutes and resets its warning. `JobAlert` and `AlertKind` are `#[non_exhaustive]`. | `arko_agents/src/terminal/monitor.rs`, `arko_agents/src/terminal/warnings.rs` | [The outbox](interactive-terminals.md#the-outbox) |
| `TerminalManager::{set_prompt_cache_expiry, set_user_active_at, set_warning_wakes_within, warning_wakes_within}`, `terminal::DEFAULT_WARNINGS_WAKE_WITHIN` (2 hours) | A warning due after prompt cache expiry arrives one minute before expiry instead. The manager tracks when the user last wrote and how long warnings can wake an idle agent afterward. | `arko_agents/src/terminal/warnings.rs` | [Ending and rearming](interactive-terminals.md#ending-and-rearming) |
| `TerminalManager::{set_monitor_limits, monitor_limits}`, `terminal::MonitorLimits { per_owner, in_all, longest, warning_before, warned_from, cache_margin, alert_interval, gather, lines_per_note, bytes_per_note, line_bytes, partial_line_after, start_wait, shortest_check, longest_check, check_run_limit, check_output_bytes, first_check_wait, pattern_chars, noisy_lines, noisy_window }` | The limits of monitors started from then on. `Default` gives the values in [Ending and rearming](interactive-terminals.md#ending-and-rearming). `#[non_exhaustive]`. | `arko_agents/src/terminal/monitor.rs` | [Ending and rearming](interactive-terminals.md#ending-and-rearming) |
| `terminal::MonitorTool::{all, NAMES}` | `monitor_start` starts a monitor. `monitor_control` lists, rearms, or stops monitors. | `arko_agents/src/terminal/monitor_tools.rs` | [The monitor tools](interactive-terminals.md#the-monitor-tools) |
| `terminal::TerminalSnapshot { job_id, revision, state, input, exit_code, error, output, log_path, log_truncated, terminal }`, `terminal::OutputWindow { start, end, available_end, gap, text, raw_hex }` | A job's state and output window, as the tools return them. | `arko_agents/src/terminal/mod.rs` | [Reading output](interactive-terminals.md#reading-output) |
| `terminal::JobState::{Running, Succeeded, Failed, Cancelled, TimedOut, Interrupted}`, `JobState::is_terminal`, `terminal::InputNotice { source, prompt, prompt_truncated }`, `terminal::InputSource::{Program, PromptRule}` | A job's state, and a declared or inferred input request. | `arko_agents/src/terminal/mod.rs` | [Input requests](interactive-terminals.md#input-requests) |
| `terminal::TerminalError::{Invalid, NotOwned, StaleView, Finished, Io, Json}` | Terminal operation errors. The tools return their text as `ToolError::ExecutionFailed`. | `arko_agents/src/terminal/mod.rs` | [Input requests](interactive-terminals.md#input-requests) |

#### Map of errors and utilities (arko_agents)

| Item | What it is | Code | Docs |
|---|---|---|---|
| `ArkoAgentsError::{LLM, Tool, Io, Json, Configuration, Parsing, AssemblyError, Runtime, TaskExecution, ToolNotFound, InvalidTaskState, ChannelSend, ChannelReceive, FileOperation, UuidError, WalkDir, IgnoreError, JoinError, BuilderError, Skill}` | Validation returns `BuilderError`. Missing environment detail content gives `Configuration`. A dropped event receiver gives `ChannelSend`. Task resumption and refusal methods can return `InvalidTaskState`. Loading and saving can return `FileOperation`. | `arko_agents/src/error.rs` | [Running tasks](arko_agents-guide.md#running-tasks) |
| `utils::resolve_path` | Resolves a built-in file tool path. Trims whitespace, treats `~` and `$VAR` literally, joins the path to the working directory, and returns an absolute path. Resolves `.` and `..` without following links. | `arko_agents/src/utils.rs` | [Approvals and workspace paths](arko_agents-guide.md#approvals-and-workspace-paths) |
| `utils::is_path_in_workspace` | Checks every interpretation a tool can use for the path against the canonical working directory after resolving symbolic links. A link that leaves the workspace or has a missing target is an error. Conflicting interpretations also fail. A leading `~` otherwise counts as outside. | `arko_agents/src/utils.rs` | [Approvals and workspace paths](arko_agents-guide.md#approvals-and-workspace-paths) |
| `utils::normalize_path` | Resolves `.` and `..` without touching the file system. | `arko_agents/src/utils.rs` | [Approvals and workspace paths](arko_agents-guide.md#approvals-and-workspace-paths) |
| `utils::write_file_atomically` | Writes a temporary file in the same directory, syncs it, and renames it over the target. | `arko_agents/src/utils.rs` | [Persisted data (arko_agents)](#persisted-data-arko_agents) |
| `utils::get_file_tree` | A directory tree as text, honouring ignore files, to an optional depth. | `arko_agents/src/utils.rs` | [File-tree context](context-efficiency.md#file-tree-context) |
| `utils::{get_current_working_directory_string, get_operating_system, get_current_datetime_utc}` | The process's working directory, `std::env::consts::OS`, and the UTC time in RFC 3339. | `arko_agents/src/utils.rs` | [Environment details and reminders (arko_agents)](#environment-details-and-reminders-arko_agents) |

#### Map of example binaries (arko_agents)

| Item | What it is | Code | Docs |
|---|---|---|---|
| `arko_agents_cli`, `-c`/`--agent-config`, `-w`/`--workspace-dir`, `-p`/`--prompt`, `--tool-calling-mode`, `--event-throttle-ms`, `--simplified-tool-events`, `--user-command-timeout`, `--mcp-config`, `--openai-auth-json`, `--save-task-state` | Runs one agent from a JSON configuration, asking at the terminal for approvals, answers, and recovery. | `arko_agents/examples/arko_agents_cli.rs` | [Example binaries (arko_agents)](#example-binaries-arko_agents) |
| `interactive_terminal` | An offline terminal demo. No arguments. | `arko_agents/examples/interactive_terminal.rs` | [Example binaries (arko_agents)](#example-binaries-arko_agents) |
| `examples/coder_agent.json`, `examples/native-tools-agent.json` | Example agent configurations. | `arko_agents/examples/` | [Example binaries (arko_agents)](#example-binaries-arko_agents) |

### `AgentConfig` (arko_agents)

`AgentConfig::builder(id, name, llm_config)` requires `role_description` and `instructions`, gives the other fields their defaults, and runs `AgentConfig::validate`. `AgentConfig::load_from_path` doesn't validate. The runtime runs `validate` again when a task starts. There is no `Default`.

| Field | Default and omitted | Notes |
|---|---|---|
| `id`, `name`, `role_description`, `instructions`, `llm_config` | Required | In `role_description`, `instructions`, and the task prompt, text between `{{#output_based_only}}` and `{{/output_based_only}}` is kept (without the markers) only in output-based mode. |
| `tool_config` | `AgentToolConfig::default()` | If a saved task omits this field, it uses the same defaults in output-based mode. See [Tools (arko_agents)](#tools-arko_agents). |
| `environment_details_config` | Nothing included | See [Environment details and reminders (arko_agents)](#environment-details-and-reminders-arko_agents). |
| `error_recovery_config.on_tool_execution_error` | `InformAgentAndContinue`. The error is the call's result | `PauseAndAwaitApproval` lets the turn's other calls run, then pauses once. `FailTask` fails the task at the first error. The calls it didn't run get a result saying so. |
| `llm_error_policy` | `RetryThenPauseAndAwaitApproval { max_attempts: 10 }` | See [Model-call recovery (arko_agents)](#model-call-recovery-arko_agents). |
| `llm_retry_config` | `LLMRetryConfig::default()` | See [Model-call recovery (arko_agents)](#model-call-recovery-arko_agents). |
| `user_command_timeout_seconds` | `None`. A waiting task waits indefinitely | Sets a deadline in seconds for each wait. If no decision arrives by then, the task returns `Interrupted`. Pending calls get a result saying approval timed out. `InjectContext` and ignored commands don't extend the deadline. The timeout doesn't apply after `UserCommand::HostDeciding` or during runs with `HostDecisions` set to `true` (see [Runtime (arko_agents)](#runtime-arko_agents)). Both the builder and task startup reject `Some(0)`. |
| `user_reminder` | `None` | `UserReminder { content, frequency }`, appended under `# Reminder`. |
| `skills_config` | `None` | Read by `SkillManager::load`. The runtime itself reads only `load_skill_interception`. See [Skills, MCP, and terminals (arko_agents)](#skills-mcp-and-terminals-arko_agents). |
| `monitoring` | Nothing monitored | See [Monitoring (arko_agents)](#monitoring-arko_agents). |
| `refusal_fallback` | `None` | Opt-in `AgentLLMConfig`. A provider other than the configured model's is rejected. See [Refusals (arko_agents)](#refusals-arko_agents). |
| `handover` | `None`. The conversation grows until the task ends | Opt-in `HandoverConfig`. See [Conversation handover (arko_agents)](#conversation-handover-arko_agents). |
| `claude_code` | `None` runs `claude` from `PATH` without user settings files (`--setting-sources=` and `--strict-mcp-config`). The agent's system prompt follows Claude Code's. `Bash` and `PowerShell` use the default command guard with empty `command_rules`. Each `Bash` call starts in the workspace (`CLAUDE_BASH_MAINTAIN_PROJECT_WORKING_DIR=1`). Self-updates are disabled (`DISABLE_AUTOUPDATER=1`). `env` can override both variables. | `validate` accepts this only for Claude Code models. Use `Native` tool calling and a Claude Code model for any `refusal_fallback` (one turn after a refusal that stands). Claude Code built-ins require a Claude Code model. `AskUserQuestion`, `ExitPlanMode`, and `EnterPlanMode` are unavailable. Built-ins reject `tool_timeout_seconds` and `parallel_safe` overrides. See [Claude Code models](arko_agents-guide.md#claude-code-models). |
| `complete_task_summary_prompt_override` | `None`, the built-in description | Replaces the description of `complete_task`'s `summary` parameter, in both tool calling modes. |
| `parsing_config_override` | `None`, tags `<`, `>`, `batched_tool_call`, escape prefix `!!--!!` | Output-based mode only. A field omitted in JSON or YAML takes its default. `escape_prefix: null` turns escaping off. |

`AgentLLMConfig` stores `provider`, `model_id`, a model snapshot, and `generation_config` (defaults to `GenerationConfig::default()` if missing). Loading uses current registry data for known models. Unknown IDs keep their snapshot. Without a snapshot, OpenRouter slugs load without catalog data and other unknown IDs fail.

### Tools (arko_agents)

`ToolRegistry::new()` registers `complete_task`, `read_file`, `write_file`, `edit_file`, `apply_diff`, `list_files`, `ask_user`, `close_questions`, and `message_user`. The task can call only tools registered and enabled in its configuration. `ToolRegistry::register` replaces any tool with the same name, including built-ins. Only a built-in can replace `complete_task`.

| `AgentToolConfig` field | Default | Omitted in JSON | Notes |
|---|---|---|---|
| `available_tool_names` | `["complete_task"]` | Required when `tool_config` is given | Offered tools include `complete_task` even when unlisted unless a text reply ends the task. An unavailable native call gets an error result and `UnavailableToolAttempted`. Output-based mode treats its markup as text. List MCP, terminal, and custom tools here. `SkillManager::setup` adds `load_skill` itself. |
| `nested_only_tool_names` | `[]` | Empty, left out when empty | Tools available only through `NestedCalls`. The model never sees them, including workflow agent tools. A direct call gets an unavailable-tool response. Names must not appear in `available_tool_names` or `NEVER_NESTED`. Chats can't list nested tools. |
| `tool_calling_mode` | `Native` | `Native`. `OutputBased` in the configuration saved inside a task | `OutputBased` is legacy. Calls are parsed from the response text, one call or one batch of calls to one parallel-safe tool per response. |
| `default_auto_approve_tool_use` | `false` | `false` | All calls, including `complete_task`, require approval except `ask_user` and `close_questions`. To require approval for either exception, set `auto_approve_tool_use: Some(false)` in its entry. |
| `async_questions` | `false` | `false`, left out when `false` | `true` offers `ask_user`'s `wait`, true by default. An ask with `wait: false` returns at once, and the host delivers the answers later. See [Questions](arko_agents-guide.md#questions). |
| `default_out_of_workspace_path_policy` | `AutoReject` | `AutoReject` | `RequireApproval` asks, even for auto-approved tools. `AutoApprove` allows. Only `is_path` parameters are checked, with symbolic links resolved, when the call is admitted. It is not a sandbox. |
| `one_tool_call_per_turn` | `false` | `false` | `true` disables parallel calls in the request where the provider can (OpenAI, Anthropic, and OpenRouter, not Gemini) and runs a response's calls one at a time. `parallel_tool_calls: Some(false)` in the model's `tool_config` means the same. |
| `tool_timeout_seconds` | `Some(1200)` (`DEFAULT_TOOL_TIMEOUT_SECONDS`) | `Some(1200)`. `null` is no limit | The host stops calls that exceed this limit, kills any command they started, and treats the timeout as a tool error. The model doesn't see the limit. Zero is invalid. Tools with `uses_host_timeout` set to `false` are exempt, including terminal tools and arko_workflows' `run_workflow_agent` and `wait_for_message`. |
| `tool_specific_configs` | Empty | Empty | A `PerToolConfigOverride` per tool name, below. |
| `result_limits` | `ToolResultLimits::default()`, the overflow guard on, no caps | The default. Left out when default | See [Tool result size (arko_agents)](#tool-result-size-arko_agents). |
| `read_file_line_ranges` | `false` | `false`. Left out when `false` | `true` adds `start_line` and `end_line` to `read_file`. |
| `text_reply_as_message` | `false` | `false`. Left out when `false` | With `true`, a native plain-text reply goes to the user as `MessageToUser` without a `tool_call_id`. A note follows without error recovery. Only the first reply after a tool call or new message qualifies. Another consecutive reply counts as a response without a tool call. Claude Code sends the final text of a turn ending without `complete_task`. Output-based mode ignores this setting. |
| `text_reply_ends_task` | `false` | `false`, left out when `false` | With `true`, a native plain-text reply completes the task. The trimmed text becomes the summary (`TaskStateChanged(Completed { summary })`). The agent isn't offered `complete_task` even if listed. Text alongside calls remains a progress update. An empty response gets a note and a recovery attempt unless `Task::reply_optional` is set and the model finished normally. In that case the task completes with an empty summary. A pending handover report takes priority. Claude Code completes on a turn ending in text except after `ask_user`, on a handover report turn, or during `/compact`. Replies bypass approval and execution middleware. arko_workflows therefore rejects the setting for verified agents and agents running a completion verifier. Incompatible with `text_reply_as_message`. Output-based mode ignores this setting. |
| `chat` | `false` | `false`, left out when `false` | With `true`, the agent chats without tools, including host tools. A text reply ends the task. Handover uses a plain-text summary. |

Each `PerToolConfigOverride` field defaults to `None` and inherits the corresponding setting:

- `auto_approve_tool_use` and `out_of_workspace_path_policy` override the agent's defaults.
- `parallel_safe` overrides the tool definition.
- For `tool_timeout_seconds`, omit the field to inherit, set `null` for no limit, or supply a number. An explicit limit applies even to exempt tools.
- `max_result_tokens` works the same way. A number sets the cap and `null` removes it for this tool.

For custom tools, `ToolDefinition::parallel_safe`, `ToolDefinition::read_only`, and `ToolParameterDefinition::is_path` default to `false` when missing from JSON. The `Tool` methods `uses_host_timeout`, `interruptible`, and `allow_result_interception` default to `true`. With `interruptible` set to `false`, `CancelTask` and `SuspendTask` signal a stop and wait for the call to return. See [Stopping tool calls (arko_agents)](#stopping-tool-calls-arko_agents).

Output-based mode runs one call or a batch of calls to one tool in sequence. Native mode runs calls as follows:

- Native calls get exactly one result each. Calls run in call order under a fair read/write lock. A parallel-safe call starts once every earlier call that isn't parallel-safe has finished, and any other call waits for every earlier call. `read_file`, `list_files`, `message_user`, and `load_skill` are parallel-safe. The other built-in tools and the terminal tools are not. An MCP tool is parallel-safe only when its server marks it `readOnlyHint: true`.
- A call awaiting approval counts as unfinished. The calls after it that must wait are held with it until the approvals are decided.
- Calls after a turn-ending call don't run. Each gets a result saying so. A turn can end with `complete_task`, `ask_user`, a tool error under `FailTask`, or a middleware decision of `FailTask` or `CancelTask`. Parallel-safe calls already running finish. After approvals, only a task-ending call stops the remaining approved calls. `CancelTask` and `SuspendTask` stop running calls unless one isn't interruptible. Their results record the stop.
- `complete_task` runs alone after previous calls finish. If an earlier call in the same turn failed or was rejected, the result explains why the task didn't complete.
- By default, a response without a tool call counts as a recovery attempt. A note asks the model to continue or call `complete_task`. With `LLMErrorPolicy::PauseAndAwaitApproval` the task pauses immediately. For plain-text replies, `text_reply_as_message` sends the first reply to the user instead and `text_reply_ends_task` completes the task (see the table above).
- A `tool_config` in the model's `GenerationConfig` supplies `tool_choice` and `parallel_tool_calls`. Its tool list is ignored, with a warning in the log. Without one, no tool choice is sent.
- If a text reply ends the task and no listed tools are registered, the request omits tool configuration entirely. The system prompt omits "Tool Usage" ("Tool names" for Claude Code). Claude Code runs with `--tools ""`.

In both modes:

- Tools return their full output by default. `read_file` returns the file, `list_files` returns the tree, and command and MCP tools return everything they print. In native mode in arko's runtime, the [overflow guard](#tool-result-size-arko_agents) shortens results only when the next request would exceed the input limit. Optional caps also shorten results that exceed them.
- `write_file` isn't atomic. `edit_file` applies the entire change or none. It writes once and only after finding the text as requested.
- `apply_diff` applies every block or none. Invalid syntax, missing matches, multiple matches without `replace_all`, and overlapping blocks leave the file unchanged. The error identifies each failing block.
- `apply_diff` follows symbolic links and creates a replacement beside the target. Before writing content it copies the owner, group, permissions, ACL, and other properties. One rename (`ReplaceFileW` on Windows) replaces the target so the old file survives an error or crash. If a Windows swap fails after moving the old file aside, the tool restores it or reports its location.
- The platform table in `arko_agents/src/tool/builtins/rewrite.rs` lists properties that `apply_diff` preserves or explicitly ignores. Anything else leaves the file unchanged with an error explaining why. Examples include multiple hard links, the setuid bit, a macOS ACL, Windows file encryption, a named data stream, and unknown attributes.
- End-user command tools expand `~` and `$VAR` in their command template, split it on whitespace (no shell, no quoting), and run it in the working directory with a null stdin. The process is killed when the call is stopped. The result is stdout. A non-zero exit is a tool error carrying the exit code, stdout, and stderr. Tool parameters are never expanded. An `is_path` value `~/notes` names a directory called `~` but counts as outside the workspace.

`InterceptionFailurePolicy` in the `InterceptorConfig` passed to `run_task` defaults to `UseRawResult`. `RetryThenUseRawResult { max_attempts }` retries first. `InformAgent` and `RetryThenInformAgent { max_attempts }` add a note that the full result was used. A `max_attempts` of 0 counts as 1.

Interception skips errors, `complete_task`, `ask_user`, and tools with `allow_result_interception` set to `false` (including `list_files` and the terminal tools). To intercept `load_skill` results, set `SkillsConfig::load_skill_interception`. Its policy applies. See [Result interception and execution middleware](arko_agents-guide.md#result-interception-and-execution-middleware).

### Tool images (arko_agents)

Custom tools return `ToolOutput { text, images, receipt }` from `execute_with_output`.
Each `ToolImage` has a source description and an `arko_ai::Image`. The runtime
keeps images with their tool result, saves them with the task, and forwards them
to the model. Events and result interceptors carry the text alone.

To display images under a call, register a `ToolImageSink` through
`AgentRuntime::with_tool_image_sink` or `WorkflowBuilder::tool_image_sink`. At the end
of each call that returns images, the sink gets the original images before filtering
for the model. This covers `read_file`, MCP tools, the host's tools, and Claude Code's
`Read`. Recovery after a stopped task doesn't report the images again.

The runtime calls `tool_images_with_call_id` once with the runtime ID used in events
and the provider ID used in conversation messages. The default implementation calls
`tool_images(task_id, tool_call_id, tool_name, images)`, so existing sinks still work.
Image bytes stay out of events because workflows copy each event to every subscriber
and the event log.

The built-in `read_file` detects PNG, JPEG, GIF, and WebP by file signature.
MCP tools accept those MIME types in image blocks and embedded blob resources,
with `image/jpg` normalized to `image/jpeg`. Embedded text resources are included
in the result text. Audio, unsupported image formats, and other binary resources
get a description. Structured content supplies the text when the server omits it,
including results that also contain images.

`arko_ai::Model::sendable_image` scales down and re-encodes oversized images. The
runtime adds a notice for each image it omits:

- Any image on a model without image input.
- A URL where the provider requires data. URL images have no local size check.
- A GIF on Google. The notice suggests conversion to one of Google's [supported formats](https://ai.google.dev/gemini-api/docs/image-understanding#supported-formats).
- An image the runtime can't read or shrink enough.
- In the native runtime, any image beyond the per-request count. A handover or
  cutting the conversation back makes room.

The Claude Code runtime forwards base64 images as MCP image blocks. Its
`arko_ai::claude_code::ToolOutput::with_images` also serves images from custom
in-process tools. URL images become a text link on this path.

### Tool result size (arko_agents)

`AgentToolConfig::result_limits` (`ToolResultLimits`) holds host-side limits on what tool results add to the conversation. The model sees none of them, only a shortened result's notice.

| Setting | Default | Notes |
|---|---|---|
| `overflow_guard` | `true` | Acts if even a lower bound on the next request exceeds `LLMClient::max_input_tokens` (the model limit or ChatGPT OAuth window). Results that might fit stay intact unless their text packs more than 10 bytes per token, as long runs of spaces can. An unknown limit (OpenRouter without catalog data) disables the guard. `false` adds results in full and disables overflow recovery. |
| `margin_tokens` | `None`, 2% of the input limit, at least 4,000 tokens | When context is nearly full, the guard reserves this space for runtime additions and estimation error before dividing the remainder among results. The margin doesn't affect when the guard acts. |
| `max_result_tokens` | `None`, no cap | Opt-in cap on each result, in estimated tokens. A tool's `PerToolConfigOverride::max_result_tokens` replaces it (`null`, none). `0` is rejected. |
| `AgentToolConfig::read_file_line_ranges` | `false` | `true` adds optional `start_line` and `end_line` parameters (1-based, inclusive) to the `read_file` schema, description, and notice. When off, the tool omits them and reads the whole file even if a call supplies them. |

The guard checks all results once per turn, including parallel calls, after interceptors and distillers. It starts with the previous request's reported input and adds the reply and results at 10 bytes per token. This is more than any measured content. With o200k, code used 3.6 to 4.8 bytes per token, English 3.8 to 4.3, and padded tables 8.6. Claude's tokenizer counts more tokens for the same text.

If the request might fit, the runtime sends it. The turn boundary's context update arrives after the check (see [Conversation handover](#conversation-handover-arko_agents)). Omitting it can delay intervention but can't trigger it early. To size shortened results, the guard uses a separate estimate calibrated from the task's requests (2 to 4 bytes per token, initially 3). Neither calculation runs a tokenizer.
When overflow is certain, the guard shortens the largest results first until the request might fit:

1. Replace each large result with a preview of the start and end, an omission marker, and a notice. A preview gets 2% of the input limit, bounded to 4,000–16,000 tokens. It takes 80% from the start and cuts at line boundaries.
2. If even the previews overflow, subtract the margin from the space left by the calibrated estimate. Divide the remainder among results more than 500 tokens larger than their notices. A share under 500 tokens keeps only the notice. Smaller results stay unchanged. A notice never replaces a smaller result.

A capped result keeps the start and end up to its cap. `ToolResultShortened` reports each reduction. `ToolResult` keeps the full output.
The notice gives the original size and describes what remains. If terminal tools are available, it suggests commands to inspect the rest. For `read_file` it suggests `wc -l`, `grep -n`, `head`, `sed -n '5000,5400p'`, or a short script on the file. Otherwise it suggests `read_file` ranges if `read_file_line_ranges` is enabled or asks for less output.
Offering `terminal_start` adds `read_file::TERMINAL_HINT` to the built-in `read_file` description for large or generated files. Offering `apply_diff` adds `write_file::APPLY_DIFF_HINT` to `write_file` for partial changes. If only `edit_file` is available, it adds `write_file::EDIT_FILE_HINT` instead.

Workflows don't compare tool definitions on resume. In native mode definitions accompany each request without changing the system prompt. Output-based mode includes them in the system prompt at task startup, so saved tasks keep their original definitions.
If the provider reports `ErrorKind::ContextOverflow`, recovery shortens the largest tool result added since the last answered request and retries. It uses a preview for a result larger than one, or just the notice if the result is smaller or was shortened before. It retries at most twice in a row. A result under about 500 tokens stays intact and skips those retries.

With `handover` set or a host `HandoverThreshold`, the agent then hands over from the last answered request. It leaves out the step that overflowed (the model reply, its results, and subsequent runtime messages) but keeps later context updates. The report request starts with `handover::STEP_LEFT_OUT`. Without handover, recovery ends as for other nonretryable errors with `error_kind` set to `ContextOverflow`.
The guard covers native tool calling in arko's runtime. It doesn't cover output-based calls or Claude Code. Claude Code manages its own context and limits `Read` and `Bash`. A Claude Code handover still omits the step that exceeded the limit (see [Conversation handover](#conversation-handover-arko_agents)).

### Stopping tool calls (arko_agents)

Tools observe `TaskContext::stop`, a `StopSignal` from `arko_agents::stop`. During a call, `CancelTask` signals `Task cancelled.` and `SuspendTask` signals `Task suspended.` The host can also fire the signal supplied to `AgentRuntime::with_stop_signal`. For example, arko_workflows signals at the start of graceful wrap-up. The host signal alone doesn't cancel or suspend the task.

| Item | Default | Notes |
|---|---|---|
| `AgentRuntime::with_stop_signal` | A signal that never fires | Not saved with the task. |
| `TaskContext::new` | No call id, not recovering, `StopSignal::never()`, `MoveSignal::never()`, `ContextSignal::never()` | `TaskContext` is `#[non_exhaustive]`. Hosts that used struct literals before `stop` was added must use `new` instead. |
| `Tool::interruptible` | `true`, `CancelTask` and `SuspendTask` drop the call at once | An interruptible call can observe the host's signal during wrap-up. Cancellation and suspension drop it immediately. If `false`, the runtime signals the tool and waits for it to finish. A workflow aborts the agent after the grace period if needed. |
| `StopAwareCommand::grace` | `DEFAULT_STOP_GRACE`, 10 seconds | After the stop file is created, before `SIGTERM` (outside Unix, before the child is terminated). |
| `StopAwareCommand::terminate_grace` | `DEFAULT_TERMINATE_GRACE`, 5 seconds | After `SIGTERM`, before `SIGKILL` to the process group (Unix). Also bounds reading output a descendant holds open after a stop. |
| `StopAwareCommand::stop_file` | A fresh path in the system's temporary directory, removed afterwards | A caller-supplied path, for example inside a sandbox mount, is cleared before the child starts and left in place afterward. |

`StopAwareCommand` wraps a `tokio::process::Command`. The child gets a path through `ARKO_STOP_FILE` (`STOP_FILE_ENV`). The file doesn't exist until a stop. The grace periods start only then. With no stop, the child can run indefinitely.

`output` captures stdout and stderr with null stdin. `status` keeps the command's stdio. `StopAwareOutput::stopped` is `None` without a stop. Otherwise it reports `ChildStop::Exited` within the grace period, `Terminated` by `SIGTERM`, or `Killed`.

- On Unix the child leads a new process group. Signals go to the group. When the child exits after a stop, the group gets `SIGKILL`. A process that leaves the group with `setsid` escapes these signals.
- Outside the terminal's foreground group, the child doesn't receive Ctrl-C. A terminal read stops it with `SIGTTIN` until a stop kills it. Give a `status` child that may read stdin a file or null stdin.
- Other platforms skip `SIGTERM` and terminate only the child. Its descendants can outlive it.

Before `std::process::exit`, call `kill_stop_aware_commands()` to kill all running child groups. The exit skips destructors that would otherwise kill the children. `stop_on_signals` calls it on the third signal. Dropping a call on cancellation or timeout immediately kills the child (its group on Unix). End-user command tools stop their child immediately without `StopAwareCommand`.

### Environment details and reminders (arko_agents)

`EnvironmentDetailsConfig` has four `BuiltInEnvironmentDetail` fields (`current_working_directory`, `file_tree`, `current_datetime`, and `operating_system`) plus `file_tree_mode`. None of the details are included by default.

| Setting | Default | Notes |
|---|---|---|
| `BuiltInEnvironmentDetail::include` | `false` | Also when omitted in JSON or YAML. |
| `BuiltInEnvironmentDetail::placement` | `SystemPrompt` | Also accepts `InitialTaskPrompt` and `EachUserMessage`. The system prompt is written once at task startup. It labels the date `Task Start Datetime (UTC)`. Elsewhere the label is `Current Datetime (UTC)`. `EachUserMessage` adds details to the task prompt and to user messages carrying tool results, answers, notes, and context updates. In native mode the text follows the results. File-tree updates, output-based results added when a wait ends without a decision, and the prompt added by `Task::prepare_for_resumption_from_completed` omit them. Context updates skip details already sent in the same turn. |
| `BuiltInEnvironmentDetail::depth` | `None`, 3 | File tree only. |
| `file_tree_mode` | `Diff` | JSON `"diff"`, `"full"`. `Diff` sends a full snapshot before the first request, then a message listing changes before later requests, whatever the placement. `Full` renders the whole tree at `placement`. |
| `UserReminder::frequency` | `InitialTaskPromptOnly` | Also accepts `EveryUserMessage` and `EveryNUserMessages(n)`. The latter includes the first user message and every nth one afterward. Messages added by the runtime count. The builder and task startup reject `n = 0`. |

Developer-defined details (`DeveloperDefinableEnvironmentDetail`) are passed to `Task::new`. A dynamic provider isn't saved with the task. A task that would show a detail without content fails at start with `ArkoAgentsError::Configuration`. A dynamic provider that returns an error leaves the detail out of that message.

### Model-call recovery (arko_agents)

| `LLMErrorPolicy` | Attempts | When recovery ends |
|---|---|---|
| `RetryThenPauseAndAwaitApproval { max_attempts }` (default, 10) | `max_attempts` (0 counts as 1) | Pauses in `AwaitingErrorRecoveryApproval` |
| `RetryThenInformAgent { max_attempts }` | `max_attempts` (0 counts as 1) | Returns the task `Interrupted` |
| `InformAgentAndContinue` | No limit within the elapsed budget. 10 for unusable responses | Returns the task `Interrupted` |
| `PauseAndAwaitApproval` | 1 | Pauses at the first failure |

| `LLMRetryConfig` field | Default | Notes |
|---|---|---|
| `initial_delay_ms` | 2,000 | Must be above 0. |
| `max_delay_ms` | 64,000 | At least `initial_delay_ms`. A delay the provider asks for may exceed it. |
| `max_elapsed_ms` | 300,000 | Budget from the first failure of an episode. It bounds the waits between attempts and the decision to retry. It never cuts off a request in flight, and it stops counting while an accepted response streams. Must be above 0. |
| `jitter` | `true` | Each backoff delay is drawn between half and all of its step. A provider's delay gets up to half a step added. |
| `rate_limit_retry` | `Some(LLMRateLimitRetryConfig::default())`, 1 s to 60 s backoff, `max_wait_ms` 900,000 | With `RetryThen*`, waits for rate limits and capacity errors count against neither the attempt limit nor the elapsed budget. A separate `capacity_retry` takes precedence for capacity errors. A rate limit requesting more than `max_wait_ms` counts as a usage limit. Another rate limit after `max_wait_ms` of cumulative rate-limit waits in one episode ends recovery with `RetriesExhausted`. Capacity errors asking for longer get ordinary recovery. Other policies and JSON `null` use ordinary recovery for both. |
| `capacity_retry` | `None` | Enable `LLMCapacityRetryConfig` (30 s to 300 s backoff) with a `RetryThen*` policy to retry capacity errors until the service recovers. |
| `usage_limit_policy` | `Pause` | By default a plan limit ends recovery under every policy. `WaitUntilReset { max_wait_ms }` works with any policy if the provider reports a reset and the wait plus 31 s fits in `max_wait_ms`. It waits until reset plus 1 s, adds up to 30 s if `jitter` is on, and retries unchanged. Otherwise it behaves like `Pause`. After a wait longer than the prompt-cache lifetime, the retry reads the context uncached once. |
| `stream_idle_timeout_ms` | `None` | Sets a stream idle timeout for this agent (`LLMClient::with_stream_idle_timeout` in arko_ai). A longer gap without data truncates the stream. Recovery resends the request. Allow plenty of time. Zero is invalid. |

Retryable requests are resent unchanged without adding to the conversation. Examples include connection failures, HTTP 408, 409, 429, or 5xx, and truncated streams. An unusable response gets an immediate retry with a note to the model instead of backoff. By default this includes missing tool calls in native mode and missing or unreadable calls in output-based mode.

Authentication failures, invalid requests, refusals, and other nonretryable errors end recovery immediately. A pause records `ErrorRecoveryCause` and, for classified errors, `arko_ai::ErrorKind` in `error_kind`. `ErrorEncountered` and `Failed` after rejected recovery also include the kind. For requests over the input limit, the overflow guard first tries shortening and resending up to twice. See [Tool result size (arko_agents)](#tool-result-size-arko_agents).

Before each OpenAI request, the runtime refreshes ChatGPT OAuth credentials that expire within 5 minutes. See [Model-call recovery](arko_agents-guide.md#model-call-recovery) and [Errors and retries](arko_ai-guide.md#errors-and-retries).

A response at the output token limit emits `OutputTokenLimitReached`. Normal handling continues without automatically extending the response. A call announced during streaming but missing from the response gets `ToolRejected`.

### Monitoring (arko_agents)

Calls with plan usage (for example, ChatGPT OAuth) emit `PlanUsageReported`. If a different model serves the call, the runtime emits `ModelRerouted`. Both monitors in `AgentConfig::monitoring` default to `None`.

| Setting | Default | Notes |
|---|---|---|
| `plan_usage: Some(PlanUsageThreshold { percent, action })` | `action`, `Pause` | Set `percent` above 0 and at most 100. The runtime checks the latest report before each request. `PlanUsageThresholdReached` and a `Pause` action each occur once per window and reset. `SlowDown { delay_ms }` waits before each request while the most-used window is at or above `percent`. Claude Code agents hold each tool call instead. Slowing down spreads the same usage over more time, so it helps only near a reset. A delay at least as long as the prompt-cache lifetime causes a cache miss on every request. The runtime warns once per run. See [Choosing a plan-usage action](arko_agents-guide.md#monitoring). |
| `cache: Some(CacheMonitorConfig::default())` | `warmup_calls` 2, `window_calls` 5, `warn_below` `Some(0.5)`, `pause_below` `None` | `CacheEfficiencyReported` after each judged call (not the warm-up calls, calls without a cache figure, or refusal-fallback calls). `CacheEfficiencyLow` once per drop of the rolling efficiency below `warn_below`, after `window_calls` judged calls. `pause_below` also pauses before the next request. |

A monitor pause waits in `AwaitingErrorRecoveryApproval` (cause `Monitor`) under the pausing error policies, and returns the task `Interrupted` under the others. Approving it adds no error note.

### Conversation handover (arko_agents)

| Setting | Default | Notes |
|---|---|---|
| `HandoverConfig::at_input_tokens` | `None` | Hand over once a request's input reaches this many tokens. At least 1. |
| `HandoverConfig::at_context_fraction` | `None` | Set a fraction of the input limit above 0 and at most 1. Ignored for unknown limits. Set at least one threshold. If both are set, the lower one applies. |
| `HandoverConfig::report_request` | `DEFAULT_REPORT_REQUEST` with the `handover_report` tool, `DEFAULT_TEXT_REPORT_REQUEST` without it, `DEFAULT_CHAT_REPORT_REQUEST` for a chat (`AgentToolConfig::chat`) | The user message asking for the report. Not blank, and at most `MAX_REPORT_REQUEST_BYTES` (8,000). |
| `HandoverConfig::compact_in_claude_code` | `false`, a handover | At the threshold, `true` requests `/compact` in the same Claude Code session. If Claude Code doesn't compact, the agent hands over instead. Other models always use handover. |
| `AgentRuntime::with_handover_hook` | `HandoverSeed::for_task` restates `initial_task_prompt`. Chats (`AgentToolConfig::chat`) use `HandoverSeed::for_chat` to replay unanswered user messages with their images | The hook sees the task with its previous conversation. |
| `AgentRuntime::with_handover_threshold` | `HandoverThreshold` unset, the configured threshold | The host can raise or lower the threshold. Changes apply at the next check. Clones share the setting, but tasks don't save it. Keep it below the model's input limit. |

The runtime checks the threshold before each model request except a refusal fallback, and only when it can add a user message. If a turn's results cross the threshold, handover precedes the request that would include them.

The estimate starts with the previous request's reported input. It adds the reply (at least its reported output tokens) and results using the overflow guard's calibrated bytes per token, not its 10-byte lower bound. `HandoverRequested` and `HandoverRecord::input_tokens` record the last reported input. Claude Code uses that value for the check.

The turn boundary's context update arrives after both checks. Neither counts `InjectContext`, text from the turn context source, or the file-tree refresh until the next request reports its input. In arko_workflows the update includes start and finish notices, a graceful stop's wrap-up notice, messages, and at most one update of operator notes. That is about 16 KiB (`PROMPT_MAX_BYTES`) of notes. A single longer note appears in full up to `MAX_NOTE_BYTES` plus its label and two spaces of indentation per line.

**Requesting a report**

- With native calling and `handover` enabled, every request offers `handover_report` (`HANDOVER_REPORT_TOOL_NAME`, `report_tool_definition`). The `report` argument carries the report. A reply without a call gets a note. Calls without a report or when none is due are rejected. The conversation changes at the next turn boundary.
- Other agents submit a text reply without a tool call. A reply without text gets a note.
- During the report turn, `complete_task` is the only other call allowed.

The new conversation keeps pending context injections, task usage, and the system prompt. If `HandoverHook::handover_config` supplies a configuration, the runtime regenerates the prompt from it. Tools observing the conversation reset, the file tree is sent in full, and the cache monitor measures only the new conversation. `initial_task_prompt` stays unchanged. `UserCommand::RequestHandover` starts a handover without a threshold.

**After an overflow**

If the request still exceeds the model's limit after recovery, handover starts at the last answered request and omits the overflowing step (see [Tool result size](#tool-result-size-arko_agents)). Claude Code follows the same rule. It resumes at the message ending the last answered request with `--resume-session-at` and the UUID of the user message arko sent or the tool result Claude Code reported.

This omits the model's reply, its results, and later runtime messages. Context updates delivered since then accompany the report request. The request starts with `STEP_LEFT_OUT`. A handover can omit a step only once and only if tool results followed the last answered request. If the report request also overflows, the run ends with the error. See [Conversation handover](arko_agents-guide.md#conversation-handover).

**Claude Code compaction**

With `compact_in_claude_code`, reaching the threshold holds the next tool call and interrupts the turn. The runtime sends `/compact` between turns. If the session starts over the threshold, compaction comes first. A turn over the input limit triggers compaction immediately afterward.

The agent continues from Claude Code's summary. A message lists held calls, followed by context from `HandoverHook::on_compaction`. If the `/compact` turn ends without a `compact_boundary`, the runtime falls back to handover. If that report request also overflows, the runtime omits the step as above. Every reported compaction, including Claude Code's own, emits `ConversationCompacted`, resets tools observing the conversation, and restarts `conversation_usage_start`. See [Claude Code models](arko_agents-guide.md#claude-code-models).

### Refusals (arko_agents)

The runtime emits `RefusalReceived` and `RefusedInput` rather than automatically retrying an unchanged refusal. Depending on the error policy, the task pauses with cause `Refusal` or returns `Interrupted`. A model refusal (`RefusalSource::Model`) stays in history without its tool calls. Classifier and content-filter refusals are removed.

Use `UserCommand::ResolveRefusal` during a recovery pause or `Task::resolve_refusal` on a returned task to change the input. `ApproveErrorRecovery` adds a note and `ContinueAfterError` continues without one. Neither changes the refused input.

If `refusal_fallback` is set, the same input goes to the fallback model once (`RefusalFallback`). The refused turn is discarded. The refusal stands only if the fallback also refuses. See [Refusals](arko_agents-guide.md#refusals).

### Runtime (arko_agents)

`AgentRuntime::new(client).run_task(task, tool_registry, event_throttle_ms, simplified_tool_events, skill_prompt_context, interceptor_config, execution_middleware)` returns the event receiver, the command sender, and a join handle that resolves to `Result<Task, ArkoAgentsError>`.

| Parameter or setter | Unset means | Notes |
|---|---|---|
| `event_throttle_ms` | `None` or `0`. Every text and reasoning chunk is its own event | `Some(ms)` coalesces chunks. |
| `simplified_tool_events` | Required `bool` | In output-based mode, `true` omits `ToolParamName`, `ToolParamValueChunk`, and `ToolParamEnd`. Ignored in native mode. |
| `skill_prompt_context` | No skills in the system prompt | From `SkillManager::setup`. |
| `interceptor_config` | No result interception | `InterceptorConfig { interceptor, failure_policy }`. |
| `execution_middleware` | None | `before` and `after` every tool execution. For output supplied with an approval, only `after` (with `CallerProvided`). |
| `AgentRuntime::with_turn_context(source)` | No turn context | Asked before each model request (not a refusal-fallback request). Its text joins that turn's context update. |
| `AgentRuntime::with_host_decisions(decisions)` | `HostDecisions` `false`, waits are timed as configured | While `true`, `user_command_timeout_seconds` doesn't apply to any wait in the run. Clones share the setting. Tasks don't save it. |
| `AgentRuntime::with_task_snapshots(sink)` | No snapshots. The task is returned only when the run ends | The sink receives snapshots at safe points. Before tool calls, the runtime waits for a durable save unless every call uses `ToolRecovery::Rerun` or is a read-only Claude Code built-in. A sink error is logged and the run continues. |
| `AgentRuntime::with_stop_signal(signal)` | A signal that never fires | Reaches the tasks' tool calls as part of `TaskContext::stop`. See [Stopping tool calls (arko_agents)](#stopping-tool-calls-arko_agents). |
| `AgentRuntime::with_background_jobs(manager)` | No call moves to the background | The calls of tools whose `background_mode` isn't `Never` can move. The tasks are bound to the manager for its notes. See [Moving calls to the background](arko_agents-guide.md#moving-calls-to-the-background). |

The event channel holds 100 events and the command channel 10. A host that stops reading events blocks the run. A host that drops the event receiver ends it with `ArkoAgentsError::ChannelSend`, losing the task value. When every command sender is dropped, the task is returned `Interrupted` at its next wait or turn boundary (tools hold only weak senders).

- At the next turn boundary, `InjectContext` adds all pending context in order as one `# Workflow context update` user message. It triggers `TaskContext::context_arrived` for running calls unless the turn context source's `wakes_calls` says otherwise.
- Before returning the task, the runtime adds context received before stopping or saves it in `Task::pending_context_injections` if a user message can't go there yet. At shutdown it collects context that arrived after its last channel read. Later sends fail, so a terminal manager keeps its note for the owner's next runtime.
- `CancelTask` ends the task `Cancelled` with `CANCELLED_BY_USER`. `SuspendTask` returns it in its current state, to be saved and run again. Either fires the stop signal of the tool calls running then (`TaskContext::stop`).
- `ApproveErrorRecovery` adds a note that the user approved continuing (not after a monitor pause or for a pending refusal fallback). `ContinueAfterError { note: None }` resends the failed request unchanged, or after a tool-error pause sends the results that were waiting. `RejectErrorRecovery` fails the task.
- In `SubmitBatchToolApprovals`, a call without a decision is rejected.
- A command the current state doesn't take is ignored.

See [Running tasks](arko_agents-guide.md#running-tasks).

### Skills, MCP, and terminals (arko_agents)

| Setting | Default | Notes |
|---|---|---|
| `SkillsConfig::workspace_source` | `None` | A `SkillSource { path, include, exclude, optional }` whose `path` is joined to the `workspace_root` given to `SkillManager::load`. |
| `SkillsConfig::global_sources` | Empty | Paths are used as written. `~` is not expanded. Identical skills load once. Another skill with a name already taken gets a numeric suffix. |
| `SkillsConfig::embedded` | Empty | `EmbeddedSkill` values have no resources. They load after folder skills, and a folder skill wins a name conflict. Saved configurations omit embedded skills. When a task has none, continued, resumed, recovered, and kept-warm workflow runs use the agent's registered skills. This includes tasks loaded from saves. A reconfigured run does this only if its own skills configuration is set. `resume_from` ignores embedded skills in comparisons. Subagents use their own registered skills. |
| `SkillsConfig::on_invalid_skill` | `Warn`. An invalid skill (an embedded one too), or a missing directory, is skipped | `Error` makes `SkillManager::load` fail. A missing `optional` directory is skipped under both. |
| `SkillsConfig::load_skill_interception` | `None`, `load_skill` results are never intercepted | `Some(policy)` lets the runtime's interceptor replace them, under `policy`. |
| `SkillsConfig::model_names` | Empty, no model filter | The names the agent's model goes by. The system prompt lists only skills whose `models` match, and `auto_load` applies only to those. A skill for other models still loads by name. |
| `SkillsConfig::subagent` | `false` | `true` leaves out skills with `workers: false`. |
| `SkillsConfig::only` | `None` | `Some(names)` limits the agent to the skills with these loaded names, after deduplication and for embedded skills too. |
| `SkillsConfig::offer_when_empty` | `false` | `true` registers `load_skill` even with no skill to load, so the tool list doesn't change when one appears. |
| `McpServerConfig::args`, `McpServerConfig::env` | Empty | The server inherits the host's environment, plus `env`. |
| `TerminalConfig::new(directory)` | Shell `/bin/sh -c` (Windows `cmd.exe /D /S /C`). `output_buffer_bytes` 65,536. `max_log_bytes` 4 MiB. `excerpt_bytes` 2,000. `prompt_quiet_ms` 150. `default_timeout` `None`. `prompt_rules` for yes/no, press-a-key, and password prompts. `quiet_terminal_environment` `true`. `command_guard` on (`CommandGuard::default()`). `oom_score_adj` `Some(500)`. `memory_max_bytes` `None` | One manager locks the directory for job records and logs. PTY jobs get `TERM=dumb`, `NO_COLOR=1`, `PAGER=cat`, `GIT_PAGER=cat`, and a UTF-8 locale. Job count is unlimited. The command guard rejects commands and input that would delete, move, overwrite, or reformat protected paths or paths outside the working directory. Only `dangerously_allow_all_commands` permits changes to protected paths. `allow_outside_workspace` and `allowed_paths` control outside access. `rules` starts empty. Linux children write `oom_score_adj` before exec. On Linux, `memory_max_bytes` uses a `systemd-run --user --scope` cgroup when available. Windows uses a Job Object limit. macOS ignores the setting. |

Call `SkillManager::load` and then `setup` on the configuration the task will use. Do this before `Task::new` copies the configuration or on a loaded task's `agent_config`. arko_workflows does this for its agents. If on-demand skills exist or `offer_when_empty` is set, `setup` registers `load_skill` and adds it to `available_tool_names`. It also enables auto-approval unless a per-tool entry already exists.

`MonitorLimits::default()` allows 5 active monitors per owner and 20 overall for up to 30 minutes each. Monitors armed for at least 10 minutes warn 5 minutes before expiry. Each owner gets at most one monitor note per minute. Warnings wake an idle agent for 2 hours after the user last wrote (`DEFAULT_WARNINGS_WAKE_WITHIN`). Monitor tools register alongside terminal tools but must be listed to be offered. See [Monitors](interactive-terminals.md#monitors).

MCP tools use the name `mcp__<server>__<tool>` and return text and supported images. Without text, the result includes structured content as JSON when available. MCP tools have no `is_path` parameters, so workspace path checks don't apply. Only the host tool time limit bounds their calls.

The server's stderr goes to the log at info level. Values from `env` and `expanded` and inherited variables with secret-looking names appear as `${NAME}`. Server exit logs one warning. Subsequent calls fail as tool errors. Errors and hub failure reasons omit the command and server stderr.

`McpManager::register_tools` registers tools without offering them. Add `tool_names()` to `available_tool_names`. List terminal tools there too after registering them with `TerminalManager::register_tools`. See [MCP servers](arko_agents-guide.md#mcp-servers), [Skills](arko_agents-guide.md#skills), and [Configuration](interactive-terminals.md#configuration).

### Persisted data (arko_agents)

- Tasks, configurations, and tool definitions (`save_to_path`) are saved as pretty JSON through a temporary file and a rename. Tasks carry no format version. Their optional fields default, so tasks saved by earlier versions load.
- A task's configuration snapshot without a tool calling mode loads as `OutputBased`, the mode it ran with. A standalone configuration without one loads as `Native`.
- Tasks run with their saved configuration and system prompt. Editing the agent configuration doesn't change a saved task.
- `Failed { reason: "Task cancelled by user." }` loads as `Cancelled`. A pause saved without a cause loads with `ErrorRecoveryCause::Unknown`. A call saved without an approval reason loads with an unrecorded one. A task paused by a budget hold is saved with the cause `budget_exceeded`, which versions before it can't read.
- `allow_batched_tool_calls` is ignored (`false` logs a warning once). A per-tool `allow_batched_calls: false` loads as `parallel_safe: Some(false)` and `true` is ignored. A tool definition's `supports_batched_calls` is ignored.
- Restore dynamic environment-detail providers after loading a task. They aren't saved.
- Terminal jobs left `running` by a stopped host load as `interrupted`. Processes aren't reattached and monitors don't restart. A monitor record keeps the trigger, end time, and alert count. Records from before monitor support load as other jobs. Older versions interpret a monitor record as a command.
- A task saved without `parent` has none (it ran at the top level).
- A task saved without `reply_optional` loads with `false`, and `false` is not written.
- A task saved without `running_tool_calls` has none. One saved with some (by a host that crashed while its calls ran) settles them by each tool's `recovery_mode` before it goes on.
- A pause, failure, or `ErrorEncountered` event without `error_kind` loads with `None`. Writers omit `None` for compatibility with older readers. A later version's new kind loads as `Unknown`.
- Missing `result_limits`, `read_file_line_ranges`, `text_reply_as_message`, or `text_reply_ends_task` fields take their defaults. The guard is on, caps and line ranges are off, and text replies neither send messages nor end tasks. Writers omit defaults so a resumed run compares equal.

### Example binaries (arko_agents)

`arko_agents_cli` loads a `.env` file, then reads provider credentials from the environment (`LLMClient::from_env_with`).

| Flag | Default | Notes |
|---|---|---|
| `-c`, `--agent-config`. `-w`, `--workspace-dir`. `-p`, `--prompt` | Required | The workspace is created if missing, then canonicalized. |
| `--tool-calling-mode` | The configuration's | `native`, or `output_based` (also `outputbased`, `output-based`). |
| `--event-throttle-ms` | Unset, no coalescing | |
| `--simplified-tool-events <true\|false>` | `true` | |
| `--user-command-timeout SECONDS` | The configuration's | |
| `--mcp-config PATH` | No MCP | Adds the servers' tools to the agent's tools. With at least one server, switches the agent to native mode. |
| `--openai-auth-json PATH` | Environment credentials | ChatGPT OAuth from a Codex `auth.json` (`with_codex_auth_file`). The `OPENAI_OAUTH_*` variables are then not read. |
| `--save-task-state PATH` | Not saved | The final task, when the run returns it. |

The CLI prompts for tool approvals (one call at a time in a batch), `ask_user` answers, and decisions to approve or reject recovery. It loads the configured skills and continues without them if loading fails.

- `examples/coder_agent.json` uses Anthropic `claude-opus-5-5`. It omits the calling mode, so native mode applies. It asks for approval on every call and uses `PauseAndAwaitApproval` for both tool and model errors.
- `examples/native-tools-agent.json` uses OpenAI `gpt-6-sol` and auto-approves every tool.
- `interactive_terminal` takes no arguments. `ARKO_TEST_PYTHON` selects the Python interpreter (default `python3` or `python` on Windows).


## arko_workflows

Use arko_workflows to run agents from arko_agents in sequence, in parallel, or in the background. Agents can share memory, exchange messages, and work within a budget. Workflows support hooks, approval and recovery policies, context freshness checks, completion verification, tool-result distillation, durable steps, and checkpoints.

See [arko_workflows guide](arko_workflows-guide.md), [API index](../arko_workflows/INDEX.md), [DeepCoder example](../arko_workflows/examples/deepcoder/README.md), [memory reads](context-efficiency.md#memory-reads), and [tool-result distillation](context-efficiency.md#tool-result-distillation) in the context management guide.

### Map (arko_workflows)

Policies, lists, hooks, results, and tools identify agents by the name registered with `WorkflowBuilder::agent`.

**Crate**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `arko_workflows` modules | `budget`, `context`, `distillation`, `durable`, `error`, `freshness`, `hooks` (`hooks::context`), `memory` (`memory::tools`), `messaging` (`registry`, `tools`, `wait`), `notes` (`notes::control`), `persistence` (`persistence::state`), `policy`, `services`, `user_input`, `verification`, `voting`, `workflow` (`cancel`, `config`, `engine`, `result`, `stop`). `python` with the `python` feature. `workflow::engine` exports no items. | `arko_workflows/src/lib.rs` | [Imports and feature map](../arko_workflows/INDEX.md#imports-and-feature-map) |
| Root re-exports | `Workflow`, `WorkflowBuilder`, `AgentHandle`, `WorkflowError`, `WorkflowCancelHandle`, `CancelCause`, `Cancellation`, `SupportedPlatform`, `WorkflowDependency`, `WorkflowMetadata`, `AgentResult`, `AgentRunStatus`, `TaskInfo`, `WorkflowEvent`, `WorkflowResult`. Re-exports from `workflow::stop` include `StopKind`, `StopRequest`, `WrapUp`, `StopRecord`, `StoppedRun`, `Restart`, `RunStopIntent`, `stop_on_signals`. | `arko_workflows/src/lib.rs` | [Imports and feature map](../arko_workflows/INDEX.md#imports-and-feature-map) |
| `prelude` | The root re-exports except `AgentHandle`, plus each module's configuration and data types (`CheckpointRetention` included). The prelude excludes `SharedContext`, `HookContext`, `HookRegistry`, `MemoryStore`, `MessageBus`, `BallotStore`, `DurableStore`, `PersistenceManager`, `FreshnessSnapshot`, the checkpoint state types, the tool types, and the constants other than `VERIFIER_OUTPUT_CONTRACT`. | `arko_workflows/src/lib.rs` | [Imports and feature map](../arko_workflows/INDEX.md#imports-and-feature-map) |
| Feature `python` | Off by default. Compiles the PyO3 bindings. The crate builds no `cdylib` and has no `pyproject.toml`, so it is not packaged as a Python extension. | `arko_workflows/Cargo.toml` | [Python bindings](arko_workflows-guide.md#python-bindings) |

**Building a workflow**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `Workflow::builder`, `WorkflowBuilder::new` (`Default`) | An empty builder. | `arko_workflows/src/workflow/mod.rs` | [Builder signatures and defaults](../arko_workflows/INDEX.md#builder-signatures-and-defaults) |
| `WorkflowBuilder::name`, `WorkflowBuilder::workspace`, `WorkflowBuilder::llm_client`, `WorkflowBuilder::agent` | Sets the workflow name, existing workspace directory, shared `Arc<LLMClient>`, and at least one agent. All are required. Each registration name must be unique. | `arko_workflows/src/workflow/mod.rs` | [Builder defaults](#builder-defaults-arko_workflows) |
| `WorkflowBuilder::memory` | Sets memory tiers from a `MemoryConfig`. | `arko_workflows/src/workflow/mod.rs` | [Memory](#memory-arko_workflows) |
| `WorkflowBuilder::budget`, `WorkflowBuilder::budget_warning`, `WorkflowBuilder::agent_budget` | Workflow spending limit, one-time warning threshold, and one agent's cumulative limit, in dollars. | `arko_workflows/src/workflow/mod.rs` | [Builder defaults](#builder-defaults-arko_workflows) |
| `WorkflowBuilder::hook` | Registers a synchronous `HookCallback` at a `HookPoint`. | `arko_workflows/src/workflow/mod.rs` | [Hook registration and results](../arko_workflows/INDEX.md#hook-registration-and-results) |
| `WorkflowBuilder::persistence`, `WorkflowBuilder::ephemeral` | Enables checkpoints, task and event files, a persistent run ID, and durable steps. `ephemeral` clears current persistence and resume settings. | `arko_workflows/src/workflow/mod.rs` | [Persistence](#persistence-arko_workflows) |
| `WorkflowBuilder::resume_from`, `WorkflowBuilder::rename_memory_tier_on_resume`, `WorkflowBuilder::drop_memory_tier_on_resume`, `WorkflowBuilder::keep_saved_configs` | Restores a checkpoint at `build`. A saved memory tier can map to a configured tier or be discarded. With `keep_saved_configs(agents)`, saved runs of the listed agents keep their configurations. New runs use the registered ones. For saved runs the builder checks only that the tools are still registered with `agent_tool`, `global_tool`, or `resume_only_agent_tool`. | `arko_workflows/src/workflow/mod.rs` | [Resume](#resume-arko_workflows) |
| `WorkflowBuilder::metadata` | Sets the `WorkflowMetadata`. | `arko_workflows/src/workflow/mod.rs` | [Workflow metadata](../arko_workflows/INDEX.md#workflow-metadata) |
| `WorkflowBuilder::context_freshness` | Turns on context freshness tracking with a `ContextFreshnessConfig`. | `arko_workflows/src/workflow/mod.rs` | [Context freshness](#context-freshness-arko_workflows) |
| `WorkflowBuilder::global_tool`, `WorkflowBuilder::agent_tool` | Adds an `arko_agents` `Tool` for every agent, or for one agent, and adds its name to that agent's available tools. | `arko_workflows/src/workflow/mod.rs` | [Build validation and tool composition](../arko_workflows/INDEX.md#build-validation-and-tool-composition) |
| `WorkflowBuilder::resume_only_agent_tool` | Registers an `arko_agents` `Tool` for one agent's saved runs. A run that lists it and keeps its configuration (`keep_saved_configs`) can use it. `build` counts it as registered. New or reconfigured runs see it only if their configuration lists it. | `arko_workflows/src/workflow/mod.rs` | [Build validation and tool composition](../arko_workflows/INDEX.md#build-validation-and-tool-composition) |
| `WorkflowBuilder::tool_result_interceptor`, `WorkflowBuilder::agent_tool_result_interceptor`, `WorkflowBuilder::interception_failure_policy` | Tool-result interceptors for every agent or one agent, and the `InterceptionFailurePolicy` applied to each stage of an agent's interceptor chain. | `arko_workflows/src/workflow/mod.rs` | [Build validation and tool composition](../arko_workflows/INDEX.md#build-validation-and-tool-composition) |
| `WorkflowBuilder::agent_handover_threshold` | Gives one agent's runs a `HandoverThreshold` the host can change while they run. | `arko_workflows/src/workflow/mod.rs` | [Conversation handover](../arko_workflows/INDEX.md#conversation-handover) |
| `WorkflowBuilder::completion_verifier`, `WorkflowBuilder::distiller` | Adds a completion verifier or a tool-result distiller. | `arko_workflows/src/workflow/mod.rs` | [Verification and distillation](#verification-and-distillation-arko_workflows) |
| `WorkflowBuilder::workflow_services` | Enables agent-to-agent delegation through `run_workflow_agent`. | `arko_workflows/src/workflow/mod.rs` | [Messaging, services, and voting](#messaging-services-and-voting-arko_workflows) |
| `WorkflowBuilder::messaging`, `WorkflowBuilder::disable_messaging` | Sets whom each agent may message (`MessagingPolicy`), or offers no agent the messaging tools. | `arko_workflows/src/workflow/mod.rs` | [Messaging, services, and voting](#messaging-services-and-voting-arko_workflows) |
| `WorkflowBuilder::wait_for_message_timeout`, `WorkflowBuilder::agent_wait_for_message_timeout` | The `wait_for_message` time limit, for the workflow or one agent. | `arko_workflows/src/workflow/mod.rs` | [Waiting for a message](../arko_workflows/INDEX.md#waiting-for-a-message) |
| `WorkflowBuilder::user_input_handler` | Answers agents' `ask_user` questions in-process. | `arko_workflows/src/workflow/mod.rs` | [Builder defaults](#builder-defaults-arko_workflows) |
| `WorkflowBuilder::approval_policy`, `WorkflowBuilder::error_recovery_policy` | How tool-approval requests and error-recovery pauses are answered. | `arko_workflows/src/workflow/mod.rs` | [Approvals and error recovery](#approvals-and-error-recovery-arko_workflows) |
| `WorkflowBuilder::max_parallel_agents`, `WorkflowBuilder::fail_fast` | Concurrency cap and fail-fast for `run_agents_parallel`. | `arko_workflows/src/workflow/mod.rs` | [Builder defaults](#builder-defaults-arko_workflows) |
| `WorkflowBuilder::enable_voting` | Creates the ballot store and offers `cast_vote` to the named agents. | `arko_workflows/src/workflow/mod.rs` | [Messaging, services, and voting](#messaging-services-and-voting-arko_workflows) |
| `WorkflowBuilder::cancel_grace_period` | How long a stopped run waits for each running agent before aborting it. | `arko_workflows/src/workflow/mod.rs` | [Stopping a run](../arko_workflows/INDEX.md#stopping-a-run) |
| `WorkflowBuilder::build` | Validates the settings, restores a checkpoint when set, and fires `PreWorkflow`. Returns `BuilderMissing` or `BuilderInvalid` for a bad configuration. Runs no agent. | `arko_workflows/src/workflow/mod.rs` | [Build validation and tool composition](../arko_workflows/INDEX.md#build-validation-and-tool-composition) |
| `WorkflowMetadata` (`description`, `version`, `supported_platforms`, `required_dependencies`, `tags`, `missing_dependencies`), `SupportedPlatform` (`os`, `arch`, `new`, `arch()`, `matches_host`), `WorkflowDependency` (`name`, `description`, `executable`, `install_hint`, `os`, `arch`, `optional`, `new`, `executable()`, `install_hint()`, `os()`, `arch()`, `optional()`) | Serializable metadata. JSON may omit every `WorkflowMetadata` field. Dependencies are required by default (`optional` is `false`). A nonempty `supported_platforms` must include the host or `build` fails. The builder doesn't check dependencies. At startup, use `missing_dependencies` to find required and optional dependencies for this host whose `executable` is missing from `PATH` or unavailable as a file. | `arko_workflows/src/workflow/config.rs` | [Workflow metadata](../arko_workflows/INDEX.md#workflow-metadata) |
| `workflow::config::WorkflowConfig` | A serializable descriptor (`name`, `workspace`, `metadata`). It isn't re-exported. Use the builder to create workflows. | `arko_workflows/src/workflow/config.rs` | [Workflow metadata](../arko_workflows/INDEX.md#workflow-metadata) |

**Running agents**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `Workflow` | One run of a configured workflow, created by `build`. | `arko_workflows/src/workflow/mod.rs` | [Workflow execution and lifecycle](../arko_workflows/INDEX.md#workflow-execution-and-lifecycle) |
| `Workflow::run_agent` | Starts a new run of a registered agent and drives it to its result. | `arko_workflows/src/workflow/mod.rs` | [Run, continue, and spawn](../arko_workflows/INDEX.md#run-continue-and-spawn) |
| `Workflow::continue_agent`, `Workflow::continue_agent_with`, `ContinueOptions` (`images`, `config`, `cut_back_to`, `workspace`, `reply_optional`) | Continues a `Completed` or `WaitingForInput` run or a completion its verifier couldn't review. The prompt goes to the same task and run ID. `continue_agent_with` appends images after the prompt and checks them first with `Model::image_refusal`. `ContinueOptions::reconfigure(config)` changes configuration on the same model and survives resume. Workflow tools are added as for a new run, except in chats. `ContinueOptions::cut_back_to(index)` first trims any nonrunning conversation to just before a user turn for editing or regeneration. Removed notes return except one-time notes. Subagents started in the removed messages are detached, their mail withheld, and active ones stopped. `ContinueOptions::workspace(dir)` changes the directory (`Task::move_to` keeps a Claude Code session in its own directory). `ContinueOptions::reply_optional(true)` allows no reply, like `RunOptions::reply_optional`. Omit it to require a reply again. | `arko_workflows/src/workflow/mod.rs` | [Run, continue, and spawn](../arko_workflows/INDEX.md#run-continue-and-spawn) |
| `Workflow::request_report(previous, request)` | Asks a completed, waiting, or cancelled run for a report in one more turn without a handover. Success completes the run with the report as its summary. On error the run returns to its previous state. A plan limit or rejected credential can cause an `AgentPaused` recovery pause. A host stop of the workflow or agent returns `AgentStopped`. | `arko_workflows/src/workflow/mod.rs` | [Run, continue, and spawn](../arko_workflows/INDEX.md#run-continue-and-spawn) |
| `Workflow::import_agent_run(agent_name, task)` | Adds a completed task (a branch, `Task::branch`) as a run of the agent, to continue like any completed run. | `arko_workflows/src/workflow/mod.rs` | [Run, continue, and spawn](../arko_workflows/INDEX.md#run-continue-and-spawn) |
| `Workflow::refresh_prompt_cache(run)`, `AgentRuntime::refresh_prompt_cache(task, registry, skills)`, `CacheRefresh` (`usage`, `output_cap`, `resent_last_request`, `refused_cap`), `LLMClient::uses_chatgpt_oauth` | Keeps an idle run's prompt cache warm by adding a short ping to the next request and discarding the reply. The output cap is 1 token on Anthropic and 16 on OpenAI, with no cap on ChatGPT OAuth. A paused run with unanswered calls repeats its last request unchanged unless it uses the ChatGPT login. In that case the refresh is refused. A rejected cap is reported and raised once to 1,024. Claude Code uses an unsaved fork. Workflows refuse refreshes over budget, charge the agent through budget hooks, and save the cost. Unsupported on Gemini, Antigravity, and OpenRouter except Anthropic models with reasoning off. Manual Anthropic thinking budgets also rule out refresh. | `arko_agents/src/runtime/mod.rs`, `arko_workflows/src/workflow/mod.rs` | [Run, continue, and spawn](../arko_workflows/INDEX.md#run-continue-and-spawn) |
| `Workflow::resume_agent` | Continues a `Paused` result with an `AgentResume` decision. | `arko_workflows/src/workflow/mod.rs` | [Run, continue, and spawn](../arko_workflows/INDEX.md#run-continue-and-spawn) |
| `Workflow::run_agents_parallel` | Runs `(agent, prompt)` pairs concurrently (an agent may appear more than once). Returns the results in input order, or the first failure. | `arko_workflows/src/workflow/mod.rs` | [Run, continue, and spawn](../arko_workflows/INDEX.md#run-continue-and-spawn) |
| `Workflow::agent_result` | The recorded result of a run, by the task ID an error carries. | `arko_workflows/src/workflow/mod.rs` | [Run, continue, and spawn](../arko_workflows/INDEX.md#run-continue-and-spawn) |
| `Workflow::run_agent_with`, `Workflow::spawn_agent_with`, `RunOptions` (`workspace`, `images`, `config`, `reply_optional`) | `run_agent` and `spawn_agent` accept a working directory for the run. The task saves it, tools use it, and path checks allow it. Images follow the first prompt (`Task::initial_task_images`). Unsupported images fail before the run. A run can override the registered configuration, including model, provider, or runtime. The task keeps the override (`Task::reconfigured`). `RunOptions::reply_optional(true)` permits a run without a reply (`Task::reply_optional`), for example when delivering news. | `arko_workflows/src/workflow/options.rs` | [Run, continue, and spawn](../arko_workflows/INDEX.md#run-continue-and-spawn) |
| `Workflow::spawn_agent`, `AgentHandle` (`agent_name`, `wait`, `into_parts`, `Drop`) | Starts an agent without driving it. `wait` drives it like `run_agent`. `into_parts` hands the event receiver, command sender, and join handle to the caller. Dropping the handle unused aborts the agent and records no result. | `arko_workflows/src/workflow/mod.rs` | [AgentHandle](../arko_workflows/INDEX.md#agenthandle) |
| `Workflow::result`, `Workflow::subscribe_events`, `Workflow::subscribe_events_lossless`, `EventReceiver`, `Workflow::agent_status` | Returns a `WorkflowResult` snapshot or a registered agent's `AgentStatus`. A `WorkflowEvent` broadcast buffers 8,192 events without replay. Slow receivers lose the oldest events. A dedicated lossless receiver gets every event in order. Pending stream chunks are combined when it falls behind. | `arko_workflows/src/workflow/mod.rs` | [Results, state, costs, events, and pause](../arko_workflows/INDEX.md#results-state-costs-events-and-pause) |
| `Workflow::pause`, `Workflow::resume`, `Workflow::is_paused` | Pauses managed drivers before their next event. Model requests and tool calls in progress continue. | `arko_workflows/src/workflow/mod.rs` | [Results, state, costs, events, and pause](../arko_workflows/INDEX.md#results-state-costs-events-and-pause) |
| `Workflow::finish` | Fires `PostWorkflow`, saves a checkpoint, and returns the result. On a stopped run, saves a checkpoint and returns the stop's error. | `arko_workflows/src/workflow/mod.rs` | [Results, state, costs, events, and pause](../arko_workflows/INDEX.md#results-state-costs-events-and-pause) |

**Stopping a run**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `Workflow::cancel_handle`, `Workflow::cancel`, `Workflow::is_cancelled`, `Workflow::cancellation` | Stops the run, or reports whether and why it stopped. | `arko_workflows/src/workflow/mod.rs` | [Stopping a run](../arko_workflows/INDEX.md#stopping-a-run) |
| `Workflow::stop(StopRequest)`, `Workflow::is_stopping` | Stops the run with a kind and reason. During optional wrap-up, tools get a stop signal and agents are told to save progress and call `complete_task`. These completions skip verification. Only a verifier reviewing a completion from before the agent was notified can start a new run. Cancellation then records `CancelCause::Stopped`. `is_stopping` checks for a wrap-up in progress. | `arko_workflows/src/workflow/mod.rs` | [Graceful stop](../arko_workflows/INDEX.md#graceful-stop) |
| `StopRequest` (`kind`, `reason`, `wrap_up`, `new`, `operator`, `drain`, `limit`, `failure`, `wrap_up`, `wrap_up_message`), `WrapUp` (`within`, `message`), `StopKind::{Operator, Drain, Limit, Failure}` (`as_str`), `workflow::stop::wrap_up_notice` | What a stop asks for. The default is no wrap-up (cancel at once). The default notice asks agents to save their progress and call `complete_task`. | `arko_workflows/src/workflow/stop.rs` | [Graceful stop](../arko_workflows/INDEX.md#graceful-stop) |
| `AgentResult::stopped_by`, `StopRecord` (`kind`, `reason`, `timestamp`, `intent`, `is_retired`) | Records a workflow stop, cancellation, individual stop, or unreviewed completion after a wrap-up notice. An individual stop records its `intent` even if interrupted during wrap-up. Stopped runs don't count as failures. | `arko_workflows/src/workflow/result.rs`, `arko_workflows/src/workflow/stop.rs` | [Graceful stop](../arko_workflows/INDEX.md#graceful-stop) |
| `Workflow::stopped_runs`, `Workflow::restart(run, note)`, `Workflow::restart_with(run, note, options)`, `StoppedRun` (`result`, `restart`), `Restart::{Recover, Reopen, Continue}` | After `resume_from` or an individual stop for relaunch, lists stopped and interrupted runs and how to restart them. `restart` recovers, reopens, or continues each run. Retired runs aren't listed and can't restart. A run started inside a listed run's call resumes through its parent. The failed call identifies the nested run. `restart_with` sends `ContinueOptions::images` with the note on reopening or continuation. Recovery accepts neither a message nor images. | `arko_workflows/src/workflow/mod.rs`, `arko_workflows/src/workflow/stop.rs` | [Graceful stop](../arko_workflows/INDEX.md#graceful-stop) |
| `Workflow::stop_run(id, request, intent)`, `Workflow::stop_agent(name, request, intent)` (also on `WorkflowCancelHandle`), `RunStopIntent::{Retire, Relaunch}`, `workflow::stop::run_wrap_up_notice`, `WorkflowError::AgentStopped { agent, task_id, reason }` | Stops one run or all active runs of an agent with a `StopRequest` while the workflow continues. Optional wrap-up signals tools and asks the agent to save progress and call `complete_task` without verification. The run is cancelled within the grace period (`AgentStopped`, not a failure). Nested runs stop too. The result and live checkpoint record the intent. `stopped_runs` lists runs for relaunch but excludes retired ones. The caller of a delegated run gets its report and a note saying whether it can resume. | `arko_workflows/src/workflow/cancel.rs`, `arko_workflows/src/workflow/stop.rs` | [Stopping one agent run](../arko_workflows/INDEX.md#stopping-one-agent-run) |
| `stop_on_signals(handle, request)` | Ctrl-C and `SIGTERM` (Ctrl-C and Ctrl-Break on Windows) stop the run with `request`. A second signal ends a wrap-up at once. A third kills the `StopAwareCommand` children, the MCP servers, and active `TerminalManager` jobs (on Unix, `kill_stop_aware_commands`, `kill_mcp_servers`, and `kill_terminal_jobs`) and exits the process. | `arko_workflows/src/workflow/stop.rs` | [Graceful stop](../arko_workflows/INDEX.md#graceful-stop) |
| `WorkflowCancelHandle` (`cancel`, `stop`, `is_cancelled`, `is_stopping`, `cancellation`, `cancelled`) | A clonable handle usable from any task or thread. `cancel` stops the run and fires `OnWorkflowCancelled`, or returns `false` when the run is already stopped. `stop` is `Workflow::stop`. `cancelled` resolves once it is stopped. | `arko_workflows/src/workflow/cancel.rs` | [Stopping a run](../arko_workflows/INDEX.md#stopping-a-run) |
| `CancelCause` (`Requested`, `AbortedByHook { hook_point, reason }`, `Stopped { kind, reason }`, `to_error`, `agent_reason`), `Cancellation` (`cause`, `timestamp`) | The reason and time of a stop in `WorkflowResult` and checkpoints. A `Stopped` cause serializes as `Requested` with a `stop` field. Older versions ignore that field. | `arko_workflows/src/workflow/cancel.rs` | [Stopping a run](../arko_workflows/INDEX.md#stopping-a-run) |
| `workflow::cancel::DEFAULT_CANCEL_GRACE_PERIOD` | 30 seconds. | `arko_workflows/src/workflow/cancel.rs` | [Builder defaults](#builder-defaults-arko_workflows) |

**Approvals and error recovery**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `ApprovalPolicy` (`ApproveAll`, `RespectAgentConfig`, `Handler`) | Policy for answering tool approval requests. Defaults to `ApproveAll`. | `arko_workflows/src/policy.rs` | [Approvals and error recovery](#approvals-and-error-recovery-arko_workflows) |
| `ToolApprovalHandler::decide`, `ToolApprovalRequest` (`workflow_run_id`, `agent_run_id`, `agent_name`, `tool_call_id`, `tool_name`, `parameters`, `tool_description`, `reason`, `context_arrived`), `ToolApprovalOutcome` (`Approve`, `Reject { reason }`, `Pause`) | Trait for `ApprovalPolicy::Handler`. Receives each pending call with its `ApprovalReason` and `ContextSignal` and can approve, reject, or pause it. | `arko_workflows/src/policy.rs` | [Approvals and error recovery](../arko_workflows/INDEX.md#approvals-and-error-recovery) |
| `ErrorRecoveryPolicy` (`Automatic`, `Limited { max }`, `ReturnToCaller`) | How error-recovery pauses are answered. Default `Automatic`. | `arko_workflows/src/policy.rs` | [Approvals and error recovery](#approvals-and-error-recovery-arko_workflows) |
| `AgentPause` (`ToolApproval { calls }`, `ErrorRecovery { error, cause, error_kind }`, `of`, `kind`) | Why an agent paused, as `WorkflowError::AgentPaused` carries it. `kind` is `"tool_approval"` or `"error_recovery"`. `error_kind` is the model-request error's `arko_ai::ErrorKind`, when classified. | `arko_workflows/src/policy.rs` | [Approvals and error recovery](../arko_workflows/INDEX.md#approvals-and-error-recovery) |
| `AgentResume` (`ToolApprovals`, `ContinueAfterError { note }`, `FailAfterError { reason }`, `ResolveRefusal`) | The decision applied by `resume_agent`. Calls without a decision are rejected. `ResolveRefusal` requires at least one change and applies only to a `Refusal` pause or a legacy `Unknown` pause outside Claude Code. | `arko_workflows/src/policy.rs` | [Approvals and error recovery](../arko_workflows/INDEX.md#approvals-and-error-recovery) |

**Results and events**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `AgentResult` (`agent_run_id`, `agent_name`, `status`, `summary`, `error`, `stopped_by`), `of_task`, `task()`, `info()`, `total_cost`, `total_input_tokens`, `total_output_tokens`, `failure_cause`, `failure_kind`, `stopped_by()`, `TaskInfo` (`agent_config`, `initial_task_prompt`, `start_time`, `end_time`, `parent`, `reconfigured`, `usage`, `model_calls`, `latest_request`) | One run's outcome. `task()` returns its `arko_agents::Task`. For restored completed runs, the first call loads the task file once for all clones. `info()` returns everything except the conversation without reading the file. Totals cover the whole task. `total_cost` is the billed amount. After rejected recovery, `failure_cause` records why the task paused, for example `NonRetryable` for an expired login, invalid key, or bad model. Use `failure_kind` (`arko_ai::ErrorKind`) instead of matching error text when available. Examples include `Authentication` and `ContextOverflow`. `stopped_by` records a stop and is omitted from JSON when `None`. | `arko_workflows/src/workflow/result.rs` | [Result and event types](../arko_workflows/INDEX.md#result-and-event-types) |
| `AgentRunStatus` (`Completed`, `Failed`, `Interrupted`, `Cancelled`, `WaitingForInput`, `Paused`), `is_paused`, `of_state` | A run's status, from its final task state. `is_paused` is true for `WaitingForInput` and `Paused`. | `arko_workflows/src/workflow/result.rs` | [Result and event types](../arko_workflows/INDEX.md#result-and-event-types) |
| `WorkflowResult` (`workflow_run_id`, `workflow_name`, `metadata`, `total_cost`, `cost_ledger`, `agent_results`, `cancellation`) | A snapshot of results, total billed cost, the ledger, and any stop. | `arko_workflows/src/workflow/result.rs` | [Result and event types](../arko_workflows/INDEX.md#result-and-event-types) |
| `WorkflowEvent` (`timestamp`, `workflow_run_id`, `agent_name`, `agent_run_id`, `event`) | An `arko_agents` event broadcast and logged with the workflow run ID, agent name, and agent run ID. | `arko_workflows/src/workflow/result.rs` | [Result and event types](../arko_workflows/INDEX.md#result-and-event-types) |

**Hooks and human input**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `HookPoint::PreWorkflow`, `HookPoint::PostWorkflow` | At the end of a successful `build` and on `finish`. | `arko_workflows/src/hooks/mod.rs` | [HookPoint variants](../arko_workflows/INDEX.md#hookpoint-variants) |
| `HookPoint::PreAgentSpawn` | Before a run, spawn, continuation, or resume starts. | `arko_workflows/src/hooks/mod.rs` | [HookPoint variants](../arko_workflows/INDEX.md#hookpoint-variants) |
| `HookPoint::PostAgentCompletion`, `HookPoint::PostAgentFailure`, `HookPoint::PostAgentCancellation`, `HookPoint::PostAgentInterruption`, `HookPoint::OnUserInputRequired`, `HookPoint::OnAgentPaused` | The task ended in `Completed`, `Failed`, `Cancelled`, `Interrupted`, `WaitingForInput`, or `Paused`. Recovery pauses and failures after rejected recovery include `metadata["cause"]`. Classified failures also include `metadata["error_kind"]` (for example, `"authentication"` or `"context_overflow"`). | `arko_workflows/src/hooks/mod.rs` | [HookPoint variants](../arko_workflows/INDEX.md#hookpoint-variants) |
| `HookPoint::PreToolExecution`, `HookPoint::PostToolExecution` | Before and after each tool call. `Skip` at `PreToolExecution` rejects the call. | `arko_workflows/src/hooks/mod.rs` | [HookPoint variants](../arko_workflows/INDEX.md#hookpoint-variants) |
| `HookPoint::PostToolResultInterception` | The managed driver received an intercepted tool result. | `arko_workflows/src/hooks/mod.rs` | [HookPoint variants](../arko_workflows/INDEX.md#hookpoint-variants) |
| `HookPoint::OnWorkflowPause`, `HookPoint::OnWorkflowResume` | The pause flag changed. | `arko_workflows/src/hooks/mod.rs` | [HookPoint variants](../arko_workflows/INDEX.md#hookpoint-variants) |
| `HookPoint::OnWorkflowFailed` | A run call is about to return a failure (not a pause, and not `Cancelled` or `AgentStopped`). At most once per call. | `arko_workflows/src/hooks/mod.rs` | [HookPoint variants](../arko_workflows/INDEX.md#hookpoint-variants) |
| `HookPoint::OnWorkflowCancelled` | A cancellation handle stopped or cancelled the run after any wrap-up. The hook result is ignored. A graceful stop supplies `stop_kind` and `reason` metadata. | `arko_workflows/src/hooks/mod.rs` | [HookPoint variants](../arko_workflows/INDEX.md#hookpoint-variants) |
| `HookPoint::OnBudgetWarning`, `HookPoint::OnBudgetExceeded` | A recorded cost reached the warning threshold for the first time, or took spending above the limit (once per crossing under the default `Pause`, every charge over it under `Cancel`). | `arko_workflows/src/hooks/mod.rs` | [HookPoint variants](../arko_workflows/INDEX.md#hookpoint-variants) |
| `HookPoint::OnAgentMessage` | `send_message` queued a message. | `arko_workflows/src/hooks/mod.rs` | [HookPoint variants](../arko_workflows/INDEX.md#hookpoint-variants) |
| `HookPoint::OnFreshnessConflict` | A tracked write made another active run's read stale. Once per stale reader. `"OnMesiConflict"` loads as this variant. | `arko_workflows/src/hooks/mod.rs` | [HookPoint variants](../arko_workflows/INDEX.md#hookpoint-variants) |
| `HookResult` (`Continue`, `Abort(String)`, `Skip`), `HookCallback` | A hook's answer. `HookCallback` is `Arc<dyn Fn(&HookContext) -> HookResult + Send + Sync>`. | `arko_workflows/src/hooks/mod.rs` | [Hook registration and results](../arko_workflows/INDEX.md#hook-registration-and-results) |
| `hooks::context::HookContext` (`timestamp`, `hook_point`, `workflow_run_id`, `workflow_name`, `agent_run_id`, `agent_name`, `tool_name`, `tool_call_id`, `tool_params`, `tool_result`, `original_tool_result`, `effective_tool_result`, `agent_summary`, `approval_reason`, `error_message`, `budget_spent`, `budget_limit`, `metadata`) | What a hook receives. The optional fields are set only at the points that fill them. | `arko_workflows/src/hooks/context.rs` | [HookContext fields](../arko_workflows/INDEX.md#hookcontext-fields) |
| `hooks::HookRegistry` (`new`, `register`, `get`, `has_hooks`) | The registered hooks by point (`SharedContext::hooks`). | `arko_workflows/src/hooks/mod.rs` | [Hook registration and results](../arko_workflows/INDEX.md#hook-registration-and-results) |
| `user_input::UserInputHandler::{respond, asked, open_questions, question_numbers, questions_recorded}`, `UserInputRequest` | Extension trait that answers an agent's `ask_user` questions, at once or later. An `Err` ends the call with `WorkflowError::Channel`. | `arko_workflows/src/user_input.rs` | [UserInputHandler and UserInputRequest](../arko_workflows/INDEX.md#userinputhandler-and-userinputrequest) |

#### Workflow tools

The workflow adds these tools to eligible agents.

| Item | What it is | Code | Docs |
|---|---|---|---|
| `read_memory` (`memory::tools::ReadMemoryTool`, `READ_MEMORY_TOOL_NAME`) | For agents that can read a tier. Takes `tier` and optional `full` and `max_chars`. Returns versioned JSON (`full`, `append`, `replace`, `unchanged`, or `partial`). Its results are never intercepted or distilled (`allow_result_interception` is false). Per-task read baselines follow `reset_context` and `observe_context`. | `arko_workflows/src/memory/tools.rs` | [Memory tools and read JSON contract](../arko_workflows/INDEX.md#memory-tools-and-read-json-contract) |
| `write_memory` (`WriteMemoryTool`, `WRITE_MEMORY_TOOL_NAME`) | For agents that can write a tier. Parameters `tier` and `content`. Appends or replaces by the tier's write mode. | `arko_workflows/src/memory/tools.rs` | [Memory tools and read JSON contract](../arko_workflows/INDEX.md#memory-tools-and-read-json-contract) |
| `list_memories` (`ListMemoriesTool`, `LIST_MEMORIES_TOOL_NAME`) | Lists accessible tiers and permissions for agents that can read or write a tier. | `arko_workflows/src/memory/tools.rs` | [Memory tools and read JSON contract](../arko_workflows/INDEX.md#memory-tools-and-read-json-contract) |
| `send_message` (`messaging::tools::SendMessageTool`, `SEND_MESSAGE_TOOL_NAME`) | For agents with a permitted recipient. Parameters `to`, `content`, optional `attachments_json`. Accepts only recipients that are running or waiting. | `arko_workflows/src/messaging/tools.rs` | [Messaging tools](../arko_workflows/INDEX.md#messaging-tools) |
| `list_recipients` (`ListRecipientsTool`, `LIST_RECIPIENTS_TOOL_NAME`) | Lists permitted recipients with roles and current status. Offered with `send_message`. | `arko_workflows/src/messaging/tools.rs` | [Messaging tools](../arko_workflows/INDEX.md#messaging-tools) |
| `wait_for_message` (`messaging::wait::WaitForMessageTool`, `WAIT_FOR_MESSAGE_TOOL_NAME`, both re-exported from `messaging::tools`) | Available to agents that can receive messages. Returns when a message or context arrives, a peer starts or finishes, the wait moves to the background (`background_mode` is `Own`), time runs out, or a stop arrives. `timeout_seconds` can only shorten the wait. The agent tool timeout is disabled (`uses_host_timeout` is false). | `arko_workflows/src/messaging/wait.rs` | [Waiting for a message](../arko_workflows/INDEX.md#waiting-for-a-message) |
| `run_workflow_agent` (`services::RUN_WORKFLOW_AGENT_TOOL_NAME`, `services::RESUME_RUN_PARAMETER`) | Allowed callers with services enabled supply `agent`, `prompt`, and optionally `resume_run`. A new run returns its completion summary. `resume_run` takes an unfinished run ID from this caller or an orphaned run, delivers `prompt` as a message, and updates `Task::parent` to this call. Cancelled runs reopen. Both paths count toward `max_active_calls` but ignore the agent tool timeout (`uses_host_timeout` is false). If a failed call left the run unfinished, the result identifies the run and explains how to resume it. An unreviewed completion after a stop's wrap-up notice includes the same information after the summary. With recovery mode `Resume`, a recovered call returns or recovers the existing run. It waits for any concurrent recovery instead of starting another run. | `arko_workflows/src/services/mod.rs` | [Workflow services and custom tools](../arko_workflows/INDEX.md#workflow-services-and-custom-tools) |
| `start_agent`, `message_agent`, `wait_for_agents`, `list_agents`, `stop_agent`, `link_agents` (`subagents::SUBAGENT_TOOL_NAMES`) | With `WorkflowBuilder::subagents`, callers can start, list, stop, and link background runs as peers. `start_agent` returns an ID like `r1` immediately. Callers and subagents exchange messages by run ID. `wait_for_agents` returns whole reports and messages (under about 40,000 bytes for Claude Code agents). Context arrival or a move to the background (`Own`) also ends the wait. | `arko_workflows/src/subagents/tools.rs` | [Background subagents](../arko_workflows/INDEX.md#background-subagents) |
| `cast_vote` (`voting::CAST_VOTE_TOOL_NAME`) | For the agents named in `enable_voting`. Parameters `ballot_id`, `option`, and `reasoning`. One vote per agent per ballot. | `arko_workflows/src/voting/mod.rs` | [The cast_vote agent tool](../arko_workflows/INDEX.md#the-cast_vote-agent-tool) |

**Memory**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `MemoryConfig` (`new`, `tier`, `global_tier`, `global_tier_with_limit`, `broadcast_tier`, `broadcast_tier_with_limit`, `tiers`, `build`) | Builds the memory tiers given to `WorkflowBuilder::memory`. | `arko_workflows/src/memory/mod.rs` | [Memory](#memory-arko_workflows) |
| `MemoryTier` (`name`, `content`, `readers`, `writers`, `write_mode`, `entries`, `max_bytes`), `text_of`, `history` | Tier content, access, write mode, history, and optional byte limit. | `arko_workflows/src/memory/mod.rs` | [Memory](../arko_workflows/INDEX.md#memory) |
| `AccessScope` (`All`, `Only(names)`, `None`), `allows` | Who may read or write a tier. | `arko_workflows/src/memory/mod.rs` | [Memory](../arko_workflows/INDEX.md#memory) |
| `WriteMode` (`AppendOnly`, `FullEdit`) | Whether a write appends (after a newline) or replaces the content. | `arko_workflows/src/memory/mod.rs` | [Memory](../arko_workflows/INDEX.md#memory) |
| `MemoryEntry`, `MemoryWrite` | A read returns the text for each write. Storage keeps the text once, either as a range in the content or in the entry. | `arko_workflows/src/memory/mod.rs` | [Memory](../arko_workflows/INDEX.md#memory) |
| `MemoryStore` (`new`, `is_empty`, `read`, `read_versioned`, `read_window`, `entries`, `write`, `write_with_context`, `list_accessible`, `access_of`, `snapshot`) | The run's store (`SharedContext::memory`) checks access on reads and writes but skips freshness checks and hooks. | `arko_workflows/src/memory/mod.rs` | [Memory store](../arko_workflows/INDEX.md#memory-store) |

**Messaging**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `MessagingPolicy` (`recipients`, `keep_for_finished`, `all`, `can_message`, `cannot_message`, `keep_messages_for_finished`, `permits`, `recipients_of`) | Controls `send_message` recipients and whether a finished agent's next run gets messages sent to it. An agent can't message itself. | `arko_workflows/src/messaging/mod.rs` | [Messaging policy](../arko_workflows/INDEX.md#messaging-policy) |
| `AgentMessage` (`id`, `from`, `from_task_id`, `to`, `content`, `attachments`, `timestamp`, `to_task_id`, `held_by`, `read_by`), `is_held_by`, `is_for`. `MessageAttachment` (`File`, `MemoryTier`, `Transcript`, `Text`) | A queued message and its typed references. | `arko_workflows/src/messaging/mod.rs` | [Messaging](../arko_workflows/INDEX.md#messaging) |
| `MessageBus` (`new`, `from_snapshot`, `roster`, `register_active`, `unregister_active`, `inject_task`, `send`, `drain`, `pending`, `pending_for`, `acknowledge`, `hand_over`, `snapshot`) | The run's message queues and live delivery (`SharedContext::messages`). `send` checks neither the policy nor statuses, and fires no hook. | `arko_workflows/src/messaging/mod.rs` | [Message bus](../arko_workflows/INDEX.md#message-bus) |
| `messaging::WORKFLOW_CONTEXT_SENDER` | `"workflow-context"`, the sender of context notices such as freshness notices. | `arko_workflows/src/messaging/mod.rs` | [Message bus](../arko_workflows/INDEX.md#message-bus) |
| `AgentStatus` (`NotStarted`, `Running`, `Waiting(WaitReason)`, `Finished(AgentRunStatus)`), `is_reachable`, `describe`. `WaitReason` (`RateLimited`, `Retrying`, `UsageLimit`, `AwaitingApproval`, `AwaitingInput`, `AwaitingMessage`, `Paused`) | An agent's status in the run, as `agent_status`, rosters, and `list_recipients` report it. | `arko_workflows/src/messaging/registry.rs` | [Agent statuses](../arko_workflows/INDEX.md#agent-statuses) |
| `WaitForMessageTimeout` (`Auto`, `Fixed(Duration)`, `resolve`, `From<Duration>`), `DEFAULT_WAIT_FOR_MESSAGE_TIMEOUT` (270 s), `MAX_WAIT_FOR_MESSAGE_TIMEOUT` (24 h) | The `wait_for_message` limit setting and its bounds. A `Fixed` limit never runs past a known cache lifetime. | `arko_workflows/src/messaging/wait.rs` | [Waiting for a message](../arko_workflows/INDEX.md#waiting-for-a-message) |

**Operator notes**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `Workflow::post_note`, `Workflow::post_note_once`, `NotesHandle::post_once`, `Workflow::notes`, `Workflow::note_image`, `Workflow::notes_handle`, `Workflow::skip_one_time_notes`, `notes::NotesHandle` (`post`, `notes`, `image`), `Note::images`, `notes::NoteImage` | Posts guidance without changing `AgentConfig`, so saved tasks can resume. Running agents get notes at the next turn boundary. Later runs get them in their initial prompt. Each note is logged once and checkpointed. One-time notes may include images without text. Images follow the update text with a label naming the note before each image. Standing notes reject images, as do recipients whose models can't accept them. `PostedNote::images` names the separately stored images (`images/` in a persisted run directory). The handle posts from any task. Repeating the host ID in `post_note_once(id, note)` returns the original note even after resume. `skip_one_time_notes` excludes earlier one-time notes when continuing a run in place of another. | `arko_workflows/src/notes/mod.rs` | [Operator notes](../arko_workflows/INDEX.md#operator-notes) |
| `notes::Note` (`text`, `audience`, `kind`, `source`, `new`, `to`, `except`, `once`, `source`), `NoteAudience` (`All`, `Only`, `Except`), `NoteKind` (`Standing`, `Once`), `NoteSource` (`Operator`, `Host`, `Agent(name)`), `PostedNote` (`id`, `seq`, `posted_at`, `note`, `images`) | A note's audience by registration name, delivery (standing or one-time), and source shown to agents. Completion verifier reviews and `notes_by_name_only` agents receive notes only when named. | `arko_workflows/src/notes/mod.rs` | [Operator notes](../arko_workflows/INDEX.md#operator-notes) |
| `notes::MAX_NOTE_BYTES` (16 KiB), `PROMPT_MAX_NOTES` (20), `PROMPT_MAX_BYTES` (16 KiB) | Limits on individual note bytes, note count, and approximate total bytes per prompt or update. Prompts keep the newest standing notes. Updates deliver the oldest new notes first and defer the rest to the next turn boundary. The first note always appears in full. | `arko_workflows/src/notes/mod.rs` | [Operator notes](../arko_workflows/INDEX.md#operator-notes) |
| `WorkflowBuilder::notes_by_name_only` | Independent roles receive notes only when named, like completion verifiers. | `arko_workflows/src/workflow/mod.rs` | [Operator notes](../arko_workflows/INDEX.md#operator-notes) |
| `WorkflowBuilder::notes_reply_hint(agent, hint)` | A host-supplied line at the end of context updates for `agent` when at least one note comes from the operator. Prompts and handovers omit it. | `arko_workflows/src/workflow/mod.rs` | [Operator notes](../arko_workflows/INDEX.md#operator-notes) |
| `WorkflowBuilder::control_folder`, `notes::control` (`post_note`, `read_notes`, `request_stop`, `read_stops`, `folder`, `ControlNote` (`id`, `at`, `note`), `ControlStop` (`id`, `at`, `run`, `agent`, `kind`, `reason`, `wrap_up_secs`, `intent`), `FOLDER`, `NOTES_FILE`, `STOPS_FILE`, `LOCK_FILE`, `STOPS_POLL_INTERVAL`) | Lets other processes post notes by appending to `<run dir>/control/notes.jsonl` under the directory lock. The workflow reads new lines at turn boundaries and agent startup. While agents run, it checks `stops.jsonl` every second for lines added after the workflow was built. These stop individual runs like `stop_run` and `stop_agent`. | `arko_workflows/src/notes/control.rs` | [The control folder](../arko_workflows/INDEX.md#the-control-folder) |

**Services and voting**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `WorkflowServicesConfig` (`allowed_callers`, `allowed_targets`, `all_callers`, `all_targets`, `max_active_calls`, `unlimited_active_calls`, `queue_active_calls`, `allow_caller`, `allow_target`, `allow_all_callers`, `allow_all_targets`, `max_active_calls(n)`, `unlimited_active_calls()`, `queue_active_calls()`), `DEFAULT_MAX_ACTIVE_CALLS` | Callers and targets for `run_workflow_agent`. The workflow-wide limit defaults to 4 concurrent calls. Excess calls can queue, or the limit can be removed. | `arko_workflows/src/services/mod.rs` | [Messaging, services, and voting](#messaging-services-and-voting-arko_workflows) |
| `WorkflowBuilder::subagents`, `subagents::SubagentsConfig` (`max_running`, `max_depth`, `peer_messages`, `max_peer_messages`, `copy_peer_messages_to_lead`, `workspaces_anywhere`, `offer_blocking_tool`, `questions_to_lead`, `workspace_provider`, `hook`, `start_parameters`, `max_failed_requests`), `DEFAULT_MAX_RUNNING`, `DEFAULT_MAX_PEER_MESSAGES`, `MAX_MAIL_BYTES`, `UPDATE_MAX_MAIL_BYTES` | Background subagents for the services' callers, the cap and queue, nesting depth, messages between subagents, workspaces, questions to the lead, and the host's hook. | `arko_workflows/src/subagents/mod.rs` | [Background subagents (arko_workflows)](#background-subagents-arko_workflows) |
| `subagents::{SubagentHook, StartRequest, StartCall, StartOutcome}` | The host adjusts a starting subagent's `AgentConfig` using the start request and its own `start_agent` parameters. The async `prepare_start` hook takes `StartCall` (`tool_call_id`, `call_id`, `stop`, `context_arrived`) and returns `StartOutcome` (`Start` or `NotStarted(String)`). `describe` adds a line to the `start_agent` result and `list_agents`. `report_note` adds a line at the end of a finish, failure, or stop notice. `offers_start_tools` controls whether a subagent can start runs. | `arko_workflows/src/subagents/mod.rs` | [Background subagents](../arko_workflows/INDEX.md#background-subagents) |
| `subagents::{WorkspaceProvider, WorkspaceRequest, IsolatedWorkspace, GitWorktreeProvider}` | `start_agent` with `isolated` creates a workspace per run and keeps it with the record. Remove it with `stop_agent`'s `remove_workspace`. `GitWorktreeProvider` creates a Git worktree on a separate branch. | `arko_workflows/src/subagents/workspace.rs` | [Background subagents](../arko_workflows/INDEX.md#background-subagents) |
| `subagents::{SubagentRecord, SubagentState, PendingLaunch, MailItem, MailKind, MailSender, SubagentsSnapshot}` | The subagent record, state, mailbox items, and checkpoint data (`WorkflowState::subagents`). `stop_requested` preserves stops before runtime registration and defaults to absent in older records. | `arko_workflows/src/subagents/mod.rs` | [Background subagents](../arko_workflows/INDEX.md#background-subagents) |
| `subagents::{SubagentEvent, SubagentEventKind}`, `Workflow::{subagents, active_subagents, subscribe_subagents, pending_news, take_news, resume_subagents, transfer_subagents, set_max_failed_requests, stop_subagent, notes_given}` | Subagent and mail controls for the host. Events also go to the log. `NewsWaiting` signals news for an idle run. `stop_subagent(run_id, request)` also stops queued and starting runs. Later messages can restart them. Descendants stop recursively with the same kind and wrap-up. `resume_subagents` stops subagents whose lead won't run again instead of relaunching them. `set_max_failed_requests` changes the retry cap for running subagents. | `arko_workflows/src/workflow/mod.rs` | [Background subagents](../arko_workflows/INDEX.md#background-subagents) |
| `WorkflowServices` (`Clone`, `is_allowed`, `is_target_allowed`, `run_agent`) | The live services, from `SharedContext::workflow_services`. `run_agent` runs a target for a caller under the same checks as the tool. | `arko_workflows/src/services/mod.rs` | [Workflow services and custom tools](../arko_workflows/INDEX.md#workflow-services-and-custom-tools) |
| `Workflow::begin_ballot`, `Workflow::finish_ballot` | Opens a ballot among the workflow's voters, and tallies it without closing it. | `arko_workflows/src/workflow/mod.rs` | [Workflow-facing resource and ballot operations](../arko_workflows/INDEX.md#workflow-facing-resource-and-ballot-operations) |
| `BallotConfig` (`question`, `options`, `eligible_voters`, `quorum`, `consensus_threshold`, `weights`, `tie_break`), `VoteOption` (`id`, `description`), `TieBreak` (`RejectTie`, `Lexicographic`), `CastVote` (`voter`, `task_id`, `option`, `reasoning`, `timestamp`), `BallotResult` (`ballot_id`, `winner`, `consensus`, `votes`), `BallotStore` (`begin`, `finish`) | Ballot configuration, votes, results, and the in-memory store (`SharedContext::ballots`). Ballots are not checkpointed. | `arko_workflows/src/voting/mod.rs` | [Structured voting](../arko_workflows/INDEX.md#structured-voting) |

**Context freshness**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `ContextFreshnessConfig` (`block_on_conflict`, `tool_effects`, `tool_effect`) | Which tool calls read or write which resources, and whether a stale write is blocked. | `arko_workflows/src/freshness/mod.rs` | [Context freshness](#context-freshness-arko_workflows) |
| `ToolResourceEffect` (`ReadFile`, `ReadDirectoryTree`, `WriteFile`, each with `parameter`) | The effect of a mapped tool, naming its path parameter. | `arko_workflows/src/freshness/mod.rs` | [Context freshness](../arko_workflows/INDEX.md#context-freshness) |
| `ResourceId` (`File`, `DirectoryTree`, `MemoryTier`, `Custom { namespace, key }`), `ActorId` (`task_id`, `agent_name`, `new`) | A tracked resource, and a reader or writer (one agent run). | `arko_workflows/src/freshness/mod.rs` | [Context freshness](../arko_workflows/INDEX.md#context-freshness) |
| `FreshnessConflict` (`resource`, `observed_version`, `current_version`, `last_writer`), `FreshnessSnapshot` | A stale read. The tracker's saved state (private fields). | `arko_workflows/src/freshness/mod.rs` | [Context freshness](../arko_workflows/INDEX.md#context-freshness) |
| `ResourceTracker` (`new`, `from_snapshot`, `snapshot`, `config`, `resource_for_tool`, `record_read`, `check_write`, `record_write`, `clear_actor`, `finish_actor`, `resume_actor`, `changed_since_read`) | The run's tracker (`SharedContext::resource_tracker`). | `arko_workflows/src/freshness/mod.rs` | [Resource tracker](../arko_workflows/INDEX.md#resource-tracker) |
| `Workflow::register_resource_read`, `Workflow::mark_resource_dirty` | Records a resource read or write from application code. Writes notify active readers with stale data. Returns `BuilderInvalid` if freshness tracking is off. | `arko_workflows/src/workflow/mod.rs` | [Workflow-facing resource and ballot operations](../arko_workflows/INDEX.md#workflow-facing-resource-and-ballot-operations) |

**Completion verification and distillation**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `CompletionVerifierConfig::correctness`, `CompletionVerifierConfig::efficiency` | Another registered agent reviews `complete_task` calls from target agents. `Efficiency` verdicts are advisory. | `arko_workflows/src/verification/mod.rs` | [Verification and distillation](#verification-and-distillation-arko_workflows) |
| `CompletionVerifierConfig::target`, `CompletionVerifierConfig::instructions`, `CompletionVerifierConfig::minor_rejection_cap`, `CompletionVerifierConfig::major_rejection_cap`, `CompletionVerifierConfig::reuse_conversation`, `CompletionVerifierConfig::include_prior_findings`, `CompletionVerifierConfig::format_retries`, `CompletionVerifierConfig::review_retries`, `CompletionVerifierConfig::repair_context` | Sets verifier options. | `arko_workflows/src/verification/mod.rs` | [Verification and distillation](#verification-and-distillation-arko_workflows) |
| `CompletionVerifierConfig` fields (`name`, `verifier_agent`, `target_agents`, `kind`, `instructions`, `max_minor_rejections`, `max_major_rejections`, `reuse_conversation`, `repair_context`, `include_prior_findings`, `max_format_retries`, `max_review_retries`), `VerificationKind`, `RepairContextConfig` (`max_bytes`) | The verifier configuration as stored and serialized. | `arko_workflows/src/verification/mod.rs` | [CompletionVerifierConfig, VerificationKind, and RepairContextConfig](../arko_workflows/INDEX.md#completionverifierconfig-verificationkind-and-repaircontextconfig) |
| `VERIFIER_OUTPUT_CONTRACT`, `VerificationDecision` (`Approved`, `RejectedMinor`, `RejectedMajor`), `VerificationRecord` (`timestamp`, `target_task_id`, `target_agent`, `verifier_name`, `verifier_agent`, `verifier_task_id`, `decision`, `feedback`) | Recorded verdicts and the required output format. The first nonempty line must be `ACCEPTED`, `REJECTED_MINOR`, or `REJECTED_MAJOR`. | `arko_workflows/src/verification/mod.rs` | [Verdict protocol and records](../arko_workflows/INDEX.md#verdict-protocol-and-records) |
| `DistillationConfig::new` and fields (`name`, `model`, `target_agents`, `target_tools`, `min_chars`, `max_output_tokens`, `instructions`, `reasoning`) | An LLM distiller that replaces large results of the named tools, for the named agents, with a summary. | `arko_workflows/src/distillation/mod.rs` | [Verification and distillation](#verification-and-distillation-arko_workflows) |
| `DistillationConfig::target_agent`, `DistillationConfig::target_tool`, `DistillationConfig::min_chars`, `DistillationConfig::max_output_tokens`, `DistillationConfig::instructions`, `DistillationConfig::reasoning`, `DistillationConfig::default_max_output_tokens` | The distiller's setters, and the output limit sent when none is set. | `arko_workflows/src/distillation/mod.rs` | [DistillationConfig](../arko_workflows/INDEX.md#distillationconfig) |
| `DistillationRecord` (`timestamp`, `task_id`, `agent_name`, `tool_name`, `config_name`, `input_chars`, `output_chars`, `cost`, `rejection`) | A distillation request records the task, agent, tool, sizes, billed cost, and reason for discarding a summary (`rejection`). Results over the distiller input limit cost nothing and have a `rejection` starting with `skipped:`. | `arko_workflows/src/distillation/mod.rs` | [DistillationRecord](../arko_workflows/INDEX.md#distillationrecord) |

**Budget and costs**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `Workflow::add_manual_cost`, `Workflow::cost_ledger` | Records an outside cost (finite, nonnegative) and fires the budget hooks. Returns `BudgetExceeded` over the limit, with the cost recorded. `cost_ledger` clones the ledger. | `arko_workflows/src/workflow/mod.rs` | [Results, state, costs, events, and pause](../arko_workflows/INDEX.md#results-state-costs-events-and-pause) |
| `Workflow::cost_totals_by_agent`, `BudgetManager::totals_by_agent`, `CostTotals` (`billed`, `list_price`, `input_tokens`, `output_tokens`, `calls`), `BudgetManager::ledger_len` | Per-agent totals update with each cost and rebuild from the ledger on resume. `ledger_len` grows by one per cost, so a host can defer recomputing figures until the ledger changes. | `arko_workflows/src/workflow/mod.rs`, `arko_workflows/src/budget/mod.rs` | [Results, state, costs, events, and pause](../arko_workflows/INDEX.md#results-state-costs-events-and-pause) |
| `BudgetManager` (`new`, `from_ledger`, `with_exceeded_policy`, `exceeded_policy`, `waits_for_raise`, `add_agent_cost`, `add_manual_cost`, `set_limit`, `set_agent_limit`, `clear_agent_limit`, `agent_limits`, `agent_limit`, `agent_spent`, `is_agent_exceeded`, `hold_reason`, `total_spent`, `is_exceeded`, `check_warning`, `remaining`, `limit`, `snapshot_ledger`) | The run's spending, limits, and ledger (`SharedContext::budget`). Records and reports costs without cancelling agents or firing hooks. | `arko_workflows/src/budget/mod.rs` | [BudgetManager](../arko_workflows/INDEX.md#budgetmanager) |
| `CostLedger` (`entries`, `total`), `CostEntry` (`amount`, `source`, `timestamp`, `metadata`), `CostSource` (`Agent { agent_name, usage }`, `Manual { description }`), `AddCostResult` (`new_total`, `warning_triggered`, `exceeded`, `exceeded_crossed`) | The cost history and one recorded cost. Agent entries keep the full `UsageInfo`. | `arko_workflows/src/budget/mod.rs` | [Cost data types](../arko_workflows/INDEX.md#cost-data-types) |

**Durable steps**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `Workflow::durable_step`, `Workflow::durable_step_with_resolver` | Runs a keyed side effect once and replays its recorded output. The resolver reconciles an earlier attempt whose outcome is unknown. | `arko_workflows/src/workflow/mod.rs` | [Durable steps](#durable-steps-arko_workflows) |
| `Workflow::in_doubt_steps`, `Workflow::resolve_in_doubt_completed`, `Workflow::resolve_in_doubt_failed`, `Workflow::authorize_in_doubt_retry` | Lists steps in doubt, and records an operator's resolution. | `arko_workflows/src/workflow/mod.rs` | [Workflow-facing durable operations](../arko_workflows/INDEX.md#workflow-facing-durable-operations) |
| `DurableStepSpec` (`key`, `instance`, `version`, `retry_policy`, `new`, `instance`, `version`, `retry_policy`, `display_key`) | A step's identity (key and instance), definition version, and retry policy. | `arko_workflows/src/durable/mod.rs` | [Step specifications, execution context, and reconciliation](../arko_workflows/INDEX.md#step-specifications-execution-context-and-reconciliation) |
| `DurableRetryPolicy` (`Never`, `WhenDefinitelyNotCompleted { max_attempts }`, `RetrySafe { max_attempts }`) | When an in-doubt step may run again. Default `Never`. | `arko_workflows/src/durable/mod.rs` | [Durable steps](#durable-steps-arko_workflows) |
| `DurableStepStatus` (`Started`, `Completed`, `InDoubt`, `PermanentlyFailed`) | A journal record's state. | `arko_workflows/src/durable/mod.rs` | [Step specifications, execution context, and reconciliation](../arko_workflows/INDEX.md#step-specifications-execution-context-and-reconciliation) |
| `DurableStepContext` (`workflow_run_id`, `step_id`, `operation_id`, `attempt`, `operation_id()`), `InDoubtContext` | What the step closure receives (use `operation_id` as an idempotency key), and what a resolver or operator sees. | `arko_workflows/src/durable/mod.rs` | [Step specifications, execution context, and reconciliation](../arko_workflows/INDEX.md#step-specifications-execution-context-and-reconciliation) |
| `ResolveInDoubt::resolve`, `InDoubtResolution` (`Completed(O)`, `DefinitelyNotCompleted`, `StillInDoubt`, `PermanentlyFailed`) | Extension trait that checks an external system for an in-doubt step's outcome. | `arko_workflows/src/durable/mod.rs` | [Step specifications, execution context, and reconciliation](../arko_workflows/INDEX.md#step-specifications-execution-context-and-reconciliation) |
| `durable::DurableStore` (`new`, `journal_path`, `workflow_run_id`, `execute`, `execute_with_resolver`, `list_in_doubt`, `operator_complete`, `operator_permanently_fail`, `operator_authorize_retry`) | The append-only journal at `<run dir>/durable/journal.jsonl`. Usable directly. | `arko_workflows/src/durable/mod.rs` | [DurableStore](../arko_workflows/INDEX.md#durablestore) |

**Persistence and checkpoints**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `PersistenceConfig` (`checkpoint_dir`, `auto_checkpoint`, `retain_checkpoints`, `event_log`, `event_flush_interval`, `task_journal`, `pretty_json`, `new`, `auto_checkpoint(b)`, `keep_last_checkpoints`, `event_log(e)`, `event_flush_interval(d)`, `task_journal(b)`, `pretty_json(b)`, `user_data`) | The run directory and what is saved there. | `arko_workflows/src/persistence/mod.rs` | [Persistence](#persistence-arko_workflows) |
| `CheckpointRetention` (`KeepAll`, `KeepLast(NonZeroUsize)`) | Which checkpoint files are kept. Default `KeepAll`. | `arko_workflows/src/persistence/mod.rs` | [Persistence](#persistence-arko_workflows) |
| `EventLog` (`Full`, `LifecycleOnly`), `DEFAULT_EVENT_FLUSH_INTERVAL` (1 s) | Which events go to `events.jsonl` and the minimum frequency for flushing buffered events. | `arko_workflows/src/persistence/mod.rs` | [Persistence](#persistence-arko_workflows) |
| Task journal (`agents/<task id>/live.json`, `persistence::LIVE_CHECKPOINT_FILE` `live-checkpoint.json`) | Running agents saved at their safe points, with the workflow's state. On by default with persistence (`task_journal(false)` turns it off). | `arko_workflows/src/persistence/mod.rs` | [Task journal and recovery](../arko_workflows/INDEX.md#task-journal-and-recovery) |
| `Workflow::set_budget`, `Workflow::set_agent_budget`, `Workflow::budget`, `Workflow::is_budget_blocked`, `Workflow::budget_blocked` | Reads or changes workflow and agent limits during a run. Raising a limit releases held agents. The next checkpoint saves the change. Check or wait for a budget hold on the whole run so the host can checkpoint and stop if it can't raise the limit. | `arko_workflows/src/workflow/mod.rs` | [Budget holds](../arko_workflows/INDEX.md#budget-holds) |
| `Workflow::set_agent_skills` | Replaces an agent's skills configuration for subsequent runs, including new conversations and later subagents. Active runs keep their skills. | `arko_workflows/src/workflow/mod.rs` | [Results, state, costs, events, and pause](../arko_workflows/INDEX.md#results-state-costs-events-and-pause) |
| `PlanBudget` (`five_hour`, `seven_day`, `chatgpt`, `claude_code`, `none`, `five_hour`, `seven_day`, `chatgpt`, `claude_code`, `limit`, `limit_for`, `is_set`), `PlanLimits` (`five_hour`, `seven_day`, `none`, `five_hour`, `seven_day`, `limit`, `is_empty`), `WorkflowBuilder::plan_budget`, `Workflow::set_plan_budget`, `Workflow::plan_budget`, `Workflow::plan_usage_spent`, `Workflow::plan_usage_spent_of`, `PlanUsageSpent`, `PlanWindow::{FiveHour, SevenDay}`, `PlanBudgetCrossing` (`plan`, `window`, `used`, `limit`), `PlanBudgetState` (`limits`, `usage`, `plans`), `PlanUsageTracking`, `PlanWindowUsage`, `WorkflowError::PlanBudgetExceeded` | Limits usage in percentage points of each subscription's five-hour and seven-day windows. ChatGPT and Claude Code count separately from their levels at startup, including resets and other use of each plan. Per-plan limits override general window limits. Like dollar budgets, plan budgets support holds, cancellation, and live increases. `WorkflowState::plan_budget` preserves usage across resumes. | `arko_workflows/src/budget/plan.rs` | [Plan budgets](../arko_workflows/INDEX.md#plan-budgets) |
| `BudgetExceededPolicy::{Pause, Cancel}`, `WorkflowBuilder::budget_exceeded_policy`, `WorkflowBuilder::wait_for_budget_raise` | Controls how a run responds to overspending and whether host-started runs wait for a budget increase. Defaults to `Pause` rather than cancellation. | `arko_workflows/src/budget/mod.rs` | [Budget holds](../arko_workflows/INDEX.md#budget-holds) |
| `Workflow::reopen_agent`, `Workflow::reopen_agent_with` | Continues a `Cancelled` run from where it stopped with a reopening notice and a prompt. `reopen_agent_with` also accepts images. Eligible runs include budget cancellations under `Cancel`, workflow stops, aborts after the grace period, and cancellations from older versions. Nested runs must be orphaned, as for `recover_agent`. Superseded runs can't reopen. | `arko_workflows/src/workflow/mod.rs` | [Run, continue, and spawn](../arko_workflows/INDEX.md#run-continue-and-spawn) |
| `Workflow::interrupted_runs`, `Workflow::recover_agent` | After `resume_from`, lists runs needing host recovery and resumes them from the saved state. This includes interrupted runs and orphaned nested runs (`task.parent` set but the parent ended or answered the call). Runs in a parent's open tool call stay with the parent. Recovery clears an orphan's parent link. Only one recovery can run at a time per run. | `arko_workflows/src/workflow/mod.rs` | [Task journal and recovery](../arko_workflows/INDEX.md#task-journal-and-recovery) |
| `Workflow::checkpoint` | Saves a checkpoint now (nothing without persistence). A failed checkpoint write is returned as an error. | `arko_workflows/src/workflow/mod.rs` | [Results, state, costs, events, and pause](../arko_workflows/INDEX.md#results-state-costs-events-and-pause) |
| `PersistenceManager` (`resolve_run_id`, `new`, `config`, `durable_store`, `save_checkpoint`, `auto_checkpoint`, `append_event`, `flush_events`, `save_agent_task`, `load_checkpoint`) | Writes a run directory. Usable directly, for example `load_checkpoint` to inspect a checkpoint before resuming. | `arko_workflows/src/persistence/mod.rs` | [PersistenceConfig and PersistenceManager](../arko_workflows/INDEX.md#persistenceconfig-and-persistencemanager) |
| `persistence::state::WorkflowState` (`workflow_run_id`, `workflow_name`, `workflow_metadata`, `checkpoint_id`, `timestamp`, `memory_snapshot`, `message_queues`, `budget_spent`, `cost_ledger`, `freshness_snapshot`, `agent_results`, `agent_runs`, `missing_task_states`, `verification_records`, `distillation_records`, `completed_agents`, `cancellation`, `agent_registry`, `notes`, `budget_limits`, `plan_budget`), `state::BudgetLimits` (`limit`, `agent_limits`), `WorkflowState::agent_results_in` | Checkpoint contents. `agent_results_in` returns results with tasks in the run directory. Completed tasks load on the first `task()` call. Others load immediately. | `arko_workflows/src/persistence/state.rs` | [Checkpoint payloads](../arko_workflows/INDEX.md#checkpoint-payloads) |
| `persistence::state::AgentRunRecord` (`agent_run_id`, `agent_name`, `status`, `summary`, `error`, `task_file`, `usage_charged`, `stopped_by`, `info`), `MissingTaskState` (`agent_run_id`, `agent_name`, `status`, `last_saved`, `reason`), `SerializableAgentResult` (`agent_name`, `summary`) | The saved task version for a result, task data excluding the conversation (`info`), a record of a run whose latest state failed to save, and a name and summary. | `arko_workflows/src/persistence/state.rs` | [Checkpoint payloads](../arko_workflows/INDEX.md#checkpoint-payloads) |
| `messaging::registry::RegistrySnapshot` (`version`, `agents`, `seen`), `AgentRecord` (`last_start`, `finished`, `last_finish`) | The agent status registry as a checkpoint saves it. | `arko_workflows/src/messaging/registry.rs` | [Checkpoint payloads](../arko_workflows/INDEX.md#checkpoint-payloads) |
| `notes::NotesSnapshot` (`notes`, `seen`, `started`, `control_offset`) | The operator notes as a checkpoint saves them (`WorkflowState::notes`, absent in checkpoints without notes). | `arko_workflows/src/notes/mod.rs` | [Checkpoint payloads](../arko_workflows/INDEX.md#checkpoint-payloads) |
| Event log (`events.jsonl`) | One JSON line per recorded agent event or posted operator note. Each includes the time and run ID. Events also include agent name and agent run ID. Notes include `note`. | `arko_workflows/src/persistence/mod.rs` | [PersistenceConfig and PersistenceManager](../arko_workflows/INDEX.md#persistenceconfig-and-persistencemanager) |

**Shared context**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `Workflow::context`, `context::SharedContext` | The run's shared state. Public fields include `workflow_run_id`, `workflow_name`, `workflow_metadata`, `workspace`, `budget`, `durable_store`, `memory`, `messages`, `messaging`, `resource_tracker`, `hooks`, `agent_configs`, `global_tools`, `agent_tools`, `agent_results`, `global_interceptors`, `agent_interceptors`, `interception_failure_policy`, `completion_verifiers`, `verification_attempts`, `verification_records`, `distillation_configs`, `distillation_records`, `workflow_services`, `paused`, `resume_notify`, `user_input_handler`, `approval_policy`, `error_recovery_policy`, `ballots`, `voters`, `event_tx`. No public constructor. | `arko_workflows/src/context/mod.rs` | [Shared context](../arko_workflows/INDEX.md#shared-context) |
| `SharedContext::message_recipients`, `SharedContext::message_senders`, `SharedContext::recipient_statuses`, `SharedContext::recipient_status` | The agents one agent may message, the agents that may message it, and their statuses. | `arko_workflows/src/context/mod.rs` | [Shared context](../arko_workflows/INDEX.md#shared-context) |

**Errors**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `WorkflowError::BuilderMissing { field }`, `WorkflowError::BuilderInvalid(String)` | A required builder setting is missing. An invalid configuration or checkpoint, an invalid durable step spec, a feature used while off (freshness, voting), a result that can't be continued or resumed, or a disallowed services caller or target. | `arko_workflows/src/error.rs` | [Workflow errors](../arko_workflows/INDEX.md#workflow-errors) |
| `WorkflowError::AgentNotFound` | No agent is registered under the name. | `arko_workflows/src/error.rs` | [Workflow errors](../arko_workflows/INDEX.md#workflow-errors) |
| `WorkflowError::UserInputRequired { agent, task_id, questions }`, `WorkflowError::AgentPaused { agent, task_id, pause }`, `WorkflowError::VerifierFailed { verifier, agent, task_id, reason }` | Pauses, not failures. The agent waits for an answer (`continue_agent`), a decision (`resume_agent`), or a continuation after its verifier couldn't review its completion. | `arko_workflows/src/error.rs` | [Workflow errors](../arko_workflows/INDEX.md#workflow-errors) |
| `WorkflowError::AgentInterrupted { agent, reason }`, `WorkflowError::AgentCancelled { agent, reason }`, `WorkflowError::AgentStopped { agent, task_id, reason }` | The task was interrupted or cancelled while the workflow was still active. `AgentStopped` means `stop_run` cancelled it individually. That isn't a failure. | `arko_workflows/src/error.rs` | [Workflow errors](../arko_workflows/INDEX.md#workflow-errors) |
| `WorkflowError::Agent`, `WorkflowError::Llm`, `WorkflowError::Tool` | Errors from arko_agents, arko_ai, and tools. A task that ended `Failed` returns `Agent(ArkoAgentsError::TaskExecution(reason))`. | `arko_workflows/src/error.rs` | [Workflow errors](../arko_workflows/INDEX.md#workflow-errors) |
| `WorkflowError::BudgetExceeded { spent, limit }`, `WorkflowError::AgentBudgetExceeded { agent, spent, limit }`, `WorkflowError::InvalidCost` | Spending strictly above the workflow or agent limit. A negative or non-finite manual cost. | `arko_workflows/src/error.rs` | [Workflow errors](../arko_workflows/INDEX.md#workflow-errors) |
| `WorkflowError::MemoryTierNotFound`, `WorkflowError::MemoryAccessDenied { agent, tier, action }`, `WorkflowError::MemoryLimitExceeded { tier, attempted, limit }` | Memory store errors. | `arko_workflows/src/error.rs` | [Workflow errors](../arko_workflows/INDEX.md#workflow-errors) |
| `WorkflowError::Cancelled`, `WorkflowError::AbortedByHook { hook_point, reason }` | The run was stopped by a cancel handle, or by a hook's `Abort`. Every run call in progress or made later returns the first cause's error. | `arko_workflows/src/error.rs` | [Workflow errors](../arko_workflows/INDEX.md#workflow-errors) |
| `WorkflowError::DurableUnavailable`, `WorkflowError::DurableDefinitionMismatch { step, details }`, `WorkflowError::DurableInDoubt { step, operation_id }`, `WorkflowError::DurablePermanentlyFailed { step, reason }`, `WorkflowError::DurableAttemptsExhausted { step }` | Durable steps without persistence. A changed definition or input for a recorded step. An unresolved earlier attempt (or one running now). A recorded permanent failure. The retry limit reached. | `arko_workflows/src/error.rs` | [Workflow errors](../arko_workflows/INDEX.md#workflow-errors) |
| `WorkflowError::Persistence`, `WorkflowError::Io`, `WorkflowError::Json`, `WorkflowError::Channel`, `WorkflowError::Deliberation` | Persisted state, file, and JSON errors. `Channel` covers join and channel failures, `UserInputHandler` errors, and the services call limit. `Deliberation` covers ballot errors. | `arko_workflows/src/error.rs` | [Workflow errors](../arko_workflows/INDEX.md#workflow-errors) |

#### Python bindings

Enable the `python` feature to use these bindings.

| Item | What it is | Code | Docs |
|---|---|---|---|
| `python::PyWorkflowBuilder`, `name`, `workspace`, `agent(name, config_path)`, `budget`, `budget_exceeded_policy(policy, wait_for_raise)`, `persistence(checkpoint_dir, auto_checkpoint, retain_checkpoints, event_log)`, `rename_memory_tier_on_resume`, `drop_memory_tier_on_resume`, `approval_policy`, `error_recovery_policy`, `max_parallel_agents`, `fail_fast`, `resume_from`, `global_memory_tier`, `cancel_grace_period`, `wait_for_message_timeout`, `agent_wait_for_message_timeout`, `build` | The Python builder. Setters return `None`, and `build` creates the client from the environment and loads the agent files. | `arko_workflows/src/python/mod.rs` | [Python bindings](#python-bindings-arko_workflows) |
| `python::PyWorkflow`, `run_agent`, `run_agents_parallel`, `continue_agent`, `resume_agent(previous, decision, note)`, `interrupted_runs`, `recover_agent`, `reopen_agent`, `set_budget`, `set_agent_budget`, `is_budget_blocked`, `agent_result`, `finish`, `cancel`, `is_cancelled`, `add_manual_cost`, `cost_ledger_json`, `checkpoint`, `read_memory`, `write_memory` | The Python workflow. The run methods are awaitable. | `arko_workflows/src/python/mod.rs` | [PyWorkflow](../arko_workflows/INDEX.md#pyworkflow) |
| `python::PyAgentResult` (`agent_name`, `summary`, `total_cost`, `status`, `agent_run_id`, `error`, `failure_cause`, `failure_kind`) | A result's read-only properties. The full result is kept for continuing it. | `arko_workflows/src/python/mod.rs` | [PyAgentResult](../arko_workflows/INDEX.md#pyagentresult) |
| Exceptions `WorkflowCancelled`, `UserInputRequired`, `AgentPaused`, `VerifierFailed` | Raised by the run methods. The last three carry `(message, agent_run_id)`. Other run errors raise `RuntimeError`. | `arko_workflows/src/python/mod.rs` | [Python bindings](../arko_workflows/INDEX.md#python-bindings) |

**Example binaries**

| Item | What it is | Code | Docs |
|---|---|---|---|
| `basic_workflow` | A two-agent sequential example. Takes no flags. | `arko_workflows/examples/basic_workflow.rs` | [Example binaries](#example-binaries-arko_workflows) |
| `deepcoder --workspace`, `--spec` | Specifies the project to modify and the specification file. Both are required. | `arko_workflows/examples/deepcoder.rs` | [Run](../arko_workflows/examples/deepcoder/README.md#run) |
| `deepcoder --state-dir`, `--resume`, `--ephemeral` | Run directory, resuming a run, and running without persistence. | `arko_workflows/examples/deepcoder.rs` | [Example binaries](#example-binaries-arko_workflows) |
| `deepcoder --budget`, `--max-minor-corrections`, `--max-efficiency-corrections`, `--max-final-corrections` | Budget and the verifiers' minor-correction caps. | `arko_workflows/examples/deepcoder.rs` | [Example binaries](#example-binaries-arko_workflows) |
| `deepcoder --shell-timeout-seconds`, `--shell-output-bytes` | Default and maximum `run_shell` timeout, and the output returned to an agent. | `arko_workflows/examples/deepcoder.rs` | [Shell tool and isolation](../arko_workflows/examples/deepcoder/README.md#shell-tool-and-isolation) |
| `forge --use-case`, `--output`, `--involvement`, `--backend` | Builds a workflow from a use case and returns a checked, documented crate. | `arko_workflows/examples/forge/main.rs` | [Forge](../arko_workflows/examples/forge/README.md) |
| `forge --trial-runs`, `--no-explorers`, `--max-active-calls`, `--resume` | Live trial runs, the explorer agents, and resuming a run. | `arko_workflows/examples/forge/main.rs` | [Example binaries](#example-binaries-arko_workflows) |
| `complete_workflow --data-dir DIR`, `--dry-run`, `--resume PATH`, `--owner TEXT` | Complete three-agent incident-report workflow. Validates without credentials in dry-run mode and can resume a checkpoint. | `arko_workflows/examples/complete_workflow.rs` | [Complete workflow example](#complete-workflow-example) |
| `index_benchmark prepare`, `prepare-variants`, `generate`, `run`, `report` (`--out`, `--arms`, `--variants`, `--concurrency`, `--codex-home`, `--mock`) | Agents answer code questions about pinned repositories using a terminal alone or with arko_index under different settings. Responses are graded blind against checked answer keys. | `arko_workflows/examples/index_benchmark/main.rs` | [Example binaries](#example-binaries-arko_workflows) |
| `runctl note RUN_DIR TEXT` (`--file`, `--to`, `--except`, `--once`, `--from-agent`, `--from-host`), `runctl stop RUN_DIR` (`--agent`, `--run`, `--wrap-up`, `--now`, `--reason`, `--relaunch`), `runctl status RUN_DIR` | Posts notes to running or stopped workflows built with `control_folder()`. Stops individual runs of a live workflow. Prints status from the latest checkpoint without model requests. | `arko_workflows/examples/runctl.rs` | [Example binaries](#example-binaries-arko_workflows) |

### Builder defaults (arko_workflows)

`build()` requires a name, an existing workspace directory, an `Arc<LLMClient>`, and at least one uniquely named agent. The workspace path is stored as an absolute path with `.` and `..` resolved but symbolic links preserved. The builder reads no credentials. With persistence enabled, `build()` creates the run directory and its `workflow-run-id` file.

| Setting | Default | Notes |
|---|---|---|
| `approval_policy` | **`ApproveAll`. Every call an agent asks approval for is approved** | Includes paths outside the workspace under `RequireApproval`. Logs one warning per agent. See [Approvals and error recovery](#approvals-and-error-recovery-arko_workflows). |
| `error_recovery_policy` | **`Automatic`, recovery without an attempt limit** | See [Approvals and error recovery](#approvals-and-error-recovery-arko_workflows). |
| `metadata` | Empty | Only `supported_platforms` is enforced. A nonempty list must include the host for `build` to succeed. To check dependencies, call `WorkflowMetadata::missing_dependencies`. Dependencies are required unless marked `optional`. |
| `memory` | No tiers, no memory tools | See [Memory](#memory-arko_workflows). |
| `budget`, `budget_warning` | None, unlimited, no warning | Set finite, nonnegative dollar amounts. Spending uses `UsageInfo::billed()`, so ChatGPT OAuth calls add zero. `budget_exceeded_policy` controls what happens over the limit. Resume keeps a higher limit saved after `Workflow::set_budget`. A limit omitted from the builder stays unset. |
| `agent_budget(agent, limit)` | None | Limits the agent's own model spend across runs, excluding distillation. `Pause` checks before each model request. `Cancel` checks each usage report and cancels the agent with `AgentBudgetExceeded` if it exceeds the limit. |
| `budget_exceeded_policy` | **`BudgetExceededPolicy::Pause`** | `Pause` holds an agent over its own or the workflow budget before the next model request. Running tools finish first. This is an error-recovery pause with cause `BudgetExceeded` regardless of error policy. Nested runs wait for a raise (`Workflow::set_budget` or `set_agent_budget`). Host-started runs return `AgentPaused`. Continue with `resume_agent` after raising the limit. New runs start on hold. `OnBudgetExceeded` fires once per crossing. In-flight requests can take spending over the limit. `Cancel` cancels driven agents with `BudgetExceeded` or `AgentBudgetExceeded`, refuses later runs, and fires `OnBudgetExceeded` for each charge over the limit. Use `reopen_agent` to continue a cancelled run. |
| `wait_for_budget_raise` | Off | Under `Pause`, a held run the host started waits for a live raise instead of returning `AgentPaused`. Turn on only when something can call `set_budget` while the run is live. |
| `hook(point, callback)` | None | Synchronous. Run in registration order, and the first result other than `Continue` ends the point. `Abort` stops the run. `Skip` is honoured only at `PreToolExecution`. |
| `persistence` | None. Nothing is saved, durable steps unavailable | See [Persistence](#persistence-arko_workflows). |
| `resume_from(checkpoint_file)` | None | Needs `persistence` whose run directory holds the checkpoint's run ID. See [Resume](#resume-arko_workflows). |
| `rename_memory_tier_on_resume`, `drop_memory_tier_on_resume` | None | See [Resume](#resume-arko_workflows). |
| `ephemeral()` | — | Clears the persistence and resume settings made so far. |
| `context_freshness` | Off | See [Context freshness](#context-freshness-arko_workflows). The default mapping covers arko's file tools and Claude Code's `Read`, `Write`, `Edit`, `MultiEdit`, and `NotebookEdit`. |
| `global_tool`, `agent_tool` | None | Adds tools to every agent or one agent. Custom tools can replace arko_agents built-ins except `complete_task`. Global tools can't use `complete_task`, `ask_user`, a memory tool name, `run_workflow_agent`, or `cast_vote`. They also can't use subagent tool names when `subagents` is set or messaging tool names offered to any agent. An agent-specific tool using a messaging name offered to that agent fails `build`. |
| `resume_only_agent_tool` | None | Registered for one agent, and added to no run's available tools. Only a saved run that keeps its configuration and lists it is offered it. |
| `tool_result_interceptor`, `agent_tool_result_interceptor` | None | Global interceptors, then the agent's, then distillers. |
| `agent_handover_threshold(agent, threshold)` | None, the configured threshold | A host-held clone of `HandoverThreshold` overrides the agent's configured threshold across its runs. Checkpoints omit the override. An unknown agent fails `build`. |
| `tool_image_sink(sink)` | None, tool images reach only the model | Gives the sink every tool call's images, keyed by run and call ID. Events carry no image bytes. |
| `background_jobs(manager)` | None, no call moves to the background | Every agent's runtime gets `AgentRuntime::with_background_jobs(manager)`. A subagent's moved calls and monitors stop when its run ends (`TerminalManager::stop_owner_watchers`). |
| `interception_failure_policy` | `UseRawResult` | Applied to each stage of the chain. A failing stage is retried as the policy allows and then skipped, keeping the earlier stages' output. |
| `completion_verifier`, `distiller` | None | See [Verification and distillation](#verification-and-distillation-arko_workflows). |
| `workflow_services` | None, no `run_workflow_agent` | See [Messaging, services, and voting](#messaging-services-and-voting-arko_workflows). |
| `subagents` | None, no background subagents | Requires `workflow_services`. See [Background subagents (arko_workflows)](#background-subagents-arko_workflows). |
| `messaging` | `MessagingPolicy::all()`. Every agent may message every other | `disable_messaging()` offers no messaging tools. |
| `notes_by_name_only(agents)` | Only completion verifier reviews require an explicit name | Other agents receive notes addressed to everyone (`NoteAudience::All`). See [Operator notes](../arko_workflows/INDEX.md#operator-notes). |
| `notes_reply_hint(agent, hint)` | No hint | Appends the agent's hint to an update only if the update carries an operator note for that agent. See [Operator notes](../arko_workflows/INDEX.md#operator-notes). |
| `control_folder()` | **Off**. No other process can post notes or stop runs | Requires `persistence` or `build` fails. `ephemeral()` disables it. Anyone who can write to the `<run dir>/control/` directory created by `build` can post notes and stop runs. Keep the run directory out of agents' reach. Without `wrap_up_secs` a stop cancels immediately. Without `intent` it retires the runs. |
| `wait_for_message_timeout`, `agent_wait_for_message_timeout` | `WaitForMessageTimeout::Auto` | The automatic deadline falls just before prompt-cache expiry, measured from the last model request. Examples are 4 min 30 s for a 5-minute lifetime and 54 min for Anthropic's 1-hour TTL. A fixed `Duration` must be positive and at most 24 hours. A known remaining cache lifetime caps the wait. |
| `user_input_handler` | None. An `ask_user` question suspends the agent and the call returns `UserInputRequired` | A handler's `Err` ends the call with `WorkflowError::Channel`. |
| `enable_voting(voters)` | Off | Offers `cast_vote` to the named agents only. |
| `max_parallel_agents(n)` | No cap | For `run_agents_parallel`. `0` fails `build`. |
| `fail_fast(bool)` | `false` | With `true`, the first failure in `run_agents_parallel` stops the others. Pauses are not failures. |
| `cancel_grace_period` | 30 s (`DEFAULT_CANCEL_GRACE_PERIOD`) | How long a stopped run waits for each running agent before aborting it. Each nesting level halves the grace period. A `StopRequest` can request a wrap-up before the grace period. The default skips wrap-up. |

The builder validates every list of agent names. For tools named by a freshness mapping or distiller, an unknown name only triggers a warning. See [Builder signatures and defaults](../arko_workflows/INDEX.md#builder-signatures-and-defaults).

### Approvals and error recovery (arko_workflows)

Workflows run without human input by default. The managed paths (`run_agent`, `continue_agent`, `resume_agent`, `run_agents_parallel`, `AgentHandle::wait`) answer approvals and error-recovery pauses under these policies. `AgentHandle::into_parts` hands both to the caller.

| `ApprovalPolicy` | Behaviour |
|---|---|
| `ApproveAll` (default) | Approves every call the agent asks approval for. |
| `RespectAgentConfig` | Pauses the agent. The call returns `WorkflowError::AgentPaused` with `AgentPause::ToolApproval`. Continue with `resume_agent`. A call without a decision is rejected. |
| `Handler(Arc<dyn ToolApprovalHandler>)` | Approves, rejects with a reason, or pauses each call. |

| `ErrorRecoveryPolicy` | Behaviour |
|---|---|
| `Automatic` (default) | After the agent exhausts its retries, an outage triggers a 30 s wait and an unchanged retry. Repeated pauses double the wait up to 15 min. A requested provider delay sets a minimum. Plan limits wait until reset plus 5 s or return to the caller if reset time is unknown. Each wait adds up to 30 s of jitter. Tool errors continue immediately. Nonretryable errors and unusable responses pause for a message or `resume_agent`. A content refusal fails the task. Both paths keep the error and its kind. Monitor pauses and failed verifier reviews return to the caller. Recovery adds nothing to the conversation. |
| `Limited { max }` | Like `Automatic` but with at most `max` recoveries per call driving the agent. Afterward a recoverable pause fails the task. Zero allows no recovery. |
| `ReturnToCaller` | Every error-recovery pause returns `AgentPaused` with `AgentPause::ErrorRecovery` (`VerifierFailed` for a completion its verifier couldn't review). |

If recovery interrupts an agent instead of pausing it, the workflow cancels the agent and returns `AgentInterrupted`. This applies to `RetryThenInformAgent` and `InformAgentAndContinue`.

An agent inside another agent's tool call (a verifier or a delegated run) can't normally pause. With `RespectAgentConfig`, its `complete_task` is approved. Other pauses stop the agent, except that a completion its verifier couldn't review stays paused.

`UserInputRequired`, `AgentPaused`, and `VerifierFailed` are pauses rather than failures. The first triggers `OnUserInputRequired` and the others trigger `OnAgentPaused`. None triggers `OnWorkflowFailed`. See [Approvals and error recovery](../arko_workflows/INDEX.md#approvals-and-error-recovery).

### Memory (arko_workflows)

| Setting | Default | Notes |
|---|---|---|
| `MemoryConfig::global_tier(name)` | Readers and writers `All`, `AppendOnly`, no size limit | `global_tier_with_limit`, `broadcast_tier(name, writers)` (writers `Only`), `broadcast_tier_with_limit`. Other readers, writers, or `FullEdit` need `tier(MemoryTier { .. })`. |
| `MemoryTier::max_bytes` | `None`, unlimited | Limits the content (not the history). A write over it fails and changes nothing. |
| `MemoryTier::write_mode` | No default on the tier (required in JSON). `WriteMode::default()` and the `MemoryConfig` helpers use `AppendOnly` | `FullEdit` replaces the content. The history keeps each version. |
| `AccessScope` | — | `All`, `Only(names)`, `None`. |

An agent gets `read_memory` if it can read a tier, `write_memory` if it can write one, and `list_memories` if either. `list_memories` hides tiers it can't access. `read_memory` results are never intercepted or distilled. See [Memory](../arko_workflows/INDEX.md#memory).

### Messaging, services, and voting (arko_workflows)

`WorkflowServicesConfig` is built with `Default` and its setters. A struct literal (`..Default::default()` included) doesn't compile outside the crate.

| Setting | Default | Notes |
|---|---|---|
| `MessagingPolicy` | Every agent may message every other | `can_message(agent, recipients)` restricts recipients. `cannot_message(agent)` disables sending. Agents with a permitted recipient get `send_message` and `list_recipients`. Potential recipients get `wait_for_message`. By default, only running or waiting agents can receive messages. Running agents get notices when a recipient starts or finishes. |
| `MessagingPolicy::keep_messages_for_finished()` | Off. A message to a finished agent is refused | When enabled, messages queue for the next continuation or new run. The finish notice says so. |
| `WorkflowServicesConfig::allowed_callers`, `allowed_targets` | Empty, **nobody** | Name them with `allow_caller` and `allow_target`. An empty caller list is only warned about. |
| `allow_all_callers()`, `allow_all_targets()` | Off | Every agent except verifier agents (and, as a target, the caller itself). |
| `max_active_calls` | 4 | Workflow-wide limit on simultaneous delegated calls, including `resume_run` calls. Excess calls fail immediately. Calls recovered after a crash count but are never refused. The limit is a `NonZeroU32`. `max_active_calls(0)` fails the build. |
| `queue_active_calls()` | Off. A call over `max_active_calls` fails | Queues excess calls until a running call ends. |
| `unlimited_active_calls()` | Off | Removes the limit on simultaneous calls. |
| `BallotConfig` | No default | `begin_ballot` requires at least 2 options with unique nonblank IDs, `quorum` of at least 1, and `consensus_threshold` from 0 to 1. Empty `eligible_voters` selects all enabled voters. Weights default to 1.0. `finish_ballot` rejects cast votes without finite positive weights. `tie_break` accepts `RejectTie` or `Lexicographic` (smallest option ID). |

### Background subagents (arko_workflows)

`WorkflowBuilder::subagents(SubagentsConfig::default())` offers service callers `start_agent`, `message_agent`, `wait_for_agents`, `list_agents`, and `stop_agent`. Their subagents get `message_agent` and `wait_for_agents`.

| `SubagentsConfig` | Default | Notes |
|---|---|---|
| `max_running` | 4 (`DEFAULT_MAX_RUNNING`) | Subagents running at once, workflow-wide. Starts and restarts over it wait in a queue, oldest first. `unlimited()` lifts it. |
| `max_depth` | 1 | At depth 1, subagents can't start subagents and don't get `run_workflow_agent`. At higher limits, subagents of callers below the limit get start tools unless `SubagentHook::offers_start_tools` restricts them. A subagent's children stop when it ends or is stopped. While children work, `complete_task` is refused five times in a row. The next call succeeds and stops them. Waiting in `wait_for_agents` frees the parent's `max_running` slot. |
| `peer_messages` | On | The lead may let its subagents message each other (`peers`, `group`, `link_agents`). Off, subagents message only their lead. |
| `max_peer_messages` | 20 (`DEFAULT_MAX_PEER_MESSAGES`) | Messages between two subagents until their lead writes to either. |
| `copy_peer_messages_to_lead` | Off | Copies each peer message to the lead without waking anyone. |
| `workspaces_anywhere` | Off. A `workspace` must be inside the caller's directory | |
| `offer_blocking_tool` | On, callers keep `run_workflow_agent` | |
| `questions_to_lead` | On. A subagent's `ask_user` goes to its lead | Off, to the workflow's `UserInputHandler`. |
| `workspace_provider`, `hook`, `start_parameters` | None | No `isolated` parameter without a provider. |
| `max_failed_requests` | None, no cap | Fails a subagent after this many consecutive model request failures. The count includes its own retries and waits for rate limits and overloads. A model response, resume, or continuation resets it. The limit doesn't apply to the run driven by the host. |

Running agents receive mail over `MAX_MAIL_BYTES` (16 KiB) as an excerpt with a file containing the full message. Each context update holds about `UPDATE_MAX_MAIL_BYTES` (48 KiB) of mail. Claude Code splits delivery across hooks because it cuts each hook's text at 10,000 characters. `stop_agent` allows two minutes for wrap-up. See [Background subagents](../arko_workflows/INDEX.md#background-subagents).

### Verification and distillation (arko_workflows)

`CompletionVerifierConfig::correctness(name, verifier_agent)` and `efficiency(..)` set a default `instructions` text. In JSON, `name`, `verifier_agent`, `kind`, and `instructions` are required.

| `CompletionVerifierConfig` | `correctness()` | `efficiency()` | Omitted in JSON |
|---|---|---|---|
| `target_agents` | Empty (fails `build`) | Same | Required |
| `max_minor_rejections` | 3 | 2 | Required |
| `max_major_rejections` | 0 (the first major rejection fails the task) | 0 (a major rejection counts as minor) | Required |
| `reuse_conversation` | `false` | `false` | `false` |
| `repair_context` | `None` (`repair_context(bytes)`, at least 1,024) | `None` | `None` |
| `include_prior_findings` | `true` | `true` | `true` |
| `max_format_retries` | 1 | 1 | 1 |
| `max_review_retries` | 1 | 1 | 1 |

A failed review doesn't fail the target. The agent is asked to call `complete_task` again up to `max_review_retries` times. After that, the task pauses and the call returns `WorkflowError::VerifierFailed`. A correctness verifier fails the task on the first rejection beyond its cap. An efficiency verifier stops reviewing at its minor cap and never fails the task by rejecting it. `repair_context` requires `reuse_conversation` and context freshness.

In JSON, every `DistillationConfig` field except `max_output_tokens` and `reasoning` is required.

| `DistillationConfig::new(name, model)` | Default | Notes |
|---|---|---|
| `target_agents`, `target_tools` | Empty (fails `build`) | Both required. `read_file` is not exempt. |
| `min_chars` | 8,000 | Results shorter than this are left alone. |
| `max_output_tokens` | `None`, 16,000, or the model's output limit when smaller (nothing over ChatGPT OAuth) | A set value is always sent (arko_ai drops it over ChatGPT OAuth, with a warning). `Some(0)` is rejected. |
| `reasoning` | `None`, the model's default | Must be for the model's provider. |

Distillation disables prompt caching except over ChatGPT OAuth. Charges count toward the workflow budget but not the agent budget. A refused or truncated summary leaves the raw result intact.

The distiller estimates the request at 3 bytes per token and adds the output limit. If the sum exceeds the distiller model's input limit, it records the skip without sending the request. The agent keeps the raw result. Its overflow guard shortens the result if it won't fit the agent's model either. See [Tool-result distillation](../arko_workflows/INDEX.md#tool-result-distillation).

### Context freshness (arko_workflows)

`ContextFreshnessConfig::default()` sets `block_on_conflict: true`. It maps the path parameters of `read_file`, `list_files` (a directory-tree read), `write_file`, `edit_file`, `apply_diff`, and Claude Code's file tools. Map other tools with `tool_effect(name, effect)`. Missing JSON fields take their defaults. Supplying `tool_effects` replaces the entire map.

If another run writes a file after a run reads it, a subsequent write by the reader is rejected with a message to reread. Another run of the same agent counts. For a directory listing, a change to any file under the directory can trigger a conflict. Set `block_on_conflict: false` to allow the write. In both modes, each active reader with stale data receives a notice and triggers `OnFreshnessConflict`.

The same rules cover memory tiers through `read_memory` (complete reads only) and `write_memory`. Track custom resources with `Workflow::register_resource_read` and `mark_resource_dirty`. See [Context freshness](../arko_workflows/INDEX.md#context-freshness).

### Durable steps (arko_workflows)

`DurableStepSpec::new(key)` sets version `"v1"`, no instance, and retry policy `Never`. JSON requires `version` and `retry_policy`. Durable steps need persistence and replay from `durable/journal.jsonl` in the run directory.

If a step closure returns an error, the step is recorded as in doubt with the error as the reason. The call returns `DurableInDoubt`.

- `Never` leaves the step in doubt until resolved.
- `WhenDefinitelyNotCompleted { max_attempts }` retries only after a resolver (`durable_step_with_resolver`) confirms the step didn't complete.
- `RetrySafe { max_attempts }` retries on the next call without a resolver.

`authorize_in_doubt_retry` allows one more attempt under `Never` or within `max_attempts` under other policies. Zero counts as one attempt. See [Durable steps](../arko_workflows/INDEX.md#durable-steps).

### Persistence (arko_workflows)

`PersistenceConfig` is built with `new(dir)` and its setters. A struct literal doesn't compile outside the crate.

| `PersistenceConfig::new(dir)` | Default | Notes |
|---|---|---|
| `auto_checkpoint` | `true` | A checkpoint after every finalized agent run and when a run is stopped. Task versions are saved either way. |
| `retain_checkpoints` | `CheckpointRetention::KeepAll`. Every checkpoint and task version is kept | `keep_last_checkpoints(n)` (`KeepLast`) keeps the newest `n` and the task versions they refer to. `n` of 0 fails the build. In Python, `retain_checkpoints=n` (0 raises `ValueError`). |
| `event_log` | `EventLog::Full`, every event, including each streamed fragment | `LifecycleOnly` leaves the fragments out. The event log is never truncated or rotated. |
| `event_flush_interval` | 1 s | State changes, run ends, and errors are written at once. |
| `task_journal` | `true`, running agents are saved as they run | At safe points the journal saves tasks to `agents/<task id>/live.json`. It rewrites `live-checkpoint.json` only when data needed on resume changes. Both files must be on disk before a tool call with side effects. Groups of `ToolRecovery::Rerun` calls and read-only Claude Code built-ins needn't wait. `latest-checkpoint` names the newest live or versioned checkpoint. Set `false` to save a run only at the end. In Python use `task_journal=`. |
| `pretty_json` | `false`. The task journal's files are compact JSON | Checkpoints and task versions are pretty JSON either way. In Python, `pretty_json=`. |

`PersistenceConfig::user_data(name)` chooses a new `<user data>/arko/workflows/<name>/<UUID>` directory on each call. An existing run directory reuses its `workflow-run-id` and durable journal even without `resume_from`.

Each checkpoint, task version, and task journal file is written to a uniquely named temporary file, synced, and renamed. Unix also syncs the directory except for background saves of the task journal. Windows retries temporary file creation and rename while another program holds the file. Opening the directory removes leftover temporary files and unreferenced live files.

The event log and durable journal append JSON lines. Each image is stored once at `images/<SHA-256>.<type>`. JSON files reference it through `persistence::images::ImageFiles`. All files use default permissions. Task versions contain full conversations. The event log contains agent output and tool results.

A failed save is logged and retried at the next checkpoint without failing the agent run. Explicit `checkpoint()` and `finish()` save regardless of `auto_checkpoint` and return an error if the checkpoint write fails. See [Persistence](../arko_workflows/INDEX.md#persistence-and-checkpoint-state).

### Resume (arko_workflows)

`WorkflowBuilder::resume_from(path)` takes a checkpoint file, not a run directory.

The workflow name and run ID must match the checkpoint. The builder supplies agents, client, tools, hooks, policies, budget limits, and metadata.

- For each limit the builder sets, resume keeps a higher limit recorded after a live increase (`budget_limits` or `plan_budget` per window and plan). Plan usage continues from each plan's original baseline. If the checkpoint predates separate plan counts, the first plan to report inherits the count.
- The builder sets memory access, limits, and write mode. The checkpoint supplies each tier's content and history by name. New tiers start as configured. A checkpoint tier missing from the builder fails `build` unless renamed with `rename_memory_tier_on_resume` or dropped with `drop_memory_tier_on_resume`.
- The builder checks user configuration for tasks eligible to continue or resume and for tasks cancelled by a stop or `cancel` (`stopped_by`). Other cancelled tasks skip the check and keep their saved configuration on reopening. Recovery also skips superseded interrupted runs like a stopped review.

Changes to checked configurations fail the build. The error lists up to ten field paths (`agent 'coder' configuration changed since its checkpoint (instructions, tool_config.available_tool_names changed); ...`). Workflow-injected tools and updated registry snapshots don't count. Use the original configuration, register the new one under another name, or include the agent in `keep_saved_configs` to check only that its tools remain registered. Restored runs keep the saved `AgentConfig` (model, instructions, and offered tools). New runs use the builder's configuration.

**Restored state**

Resume restores memory, pending messages, the cost ledger, finalized results and tasks, verification and distillation records, agent statuses, and operator notes including prior deliveries. Operator notes change instructions without touching `AgentConfig` or invalidating a resume. Background subagents keep their mailboxes. Relaunch them with `resume_subagents`. Freshness state returns if freshness tracking is configured again.

No agent runs immediately after resume. Agents active at shutdown count as finished. With the task journal enabled, their saved tasks return as `Interrupted` results and any uncharged usage is billed. A recorded stop doesn't stop the resumed workflow. Ballots, verifier repair counts, and the pause flag aren't restored.

**Restarting runs**

- `continue_agent` continues `Completed` and `WaitingForInput` runs.
- `resume_agent` answers a `Paused` run, including a budget pause. Use `reopen_agent` for a budget cancellation.
- `stopped_runs` lists runs marked `stopped_by` for `restart`.
- `recover_agent` continues an `Interrupted` run from `interrupted_runs()` at its last save. Open calls follow each tool's `recovery_mode`. Delegated runs recover with the caller and completions are reviewed again.

If a caller can't recover a delegated run or a stop cancelled it, the call result names the run. The caller can use `resume_run` with `run_workflow_agent`. Once the caller ends, `interrupted_runs()` lists the orphan. `stopped_runs()` also lists it unless the caller is itself listed.

### Python bindings (arko_workflows)

Enable the `python` feature. Defaults match Rust. Auto-checkpointing, approval of all calls, and automatic recovery are on. Parallelism is unlimited, fail-fast is off, the grace period is 30 s, and `wait_for_message` uses the automatic limit.

Python gets the client from `LLMClient::from_env()` and loads agents from files. It offers only global memory tiers and all-to-all messaging. The following Rust features aren't exposed:

- Hooks, custom tools, interceptors, `interception_failure_policy`, verifiers, distillers, services, freshness, voting, and durable steps.
- Graceful stop (`stop`, `stop_run`, `stop_agent`, `stopped_runs`, `restart`, `stop_on_signals`). Python does expose `cancel`.
- User input handlers, `Handler` approval, `ResolveRefusal`, `budget_warning`, `agent_budget`, `metadata`, and the messaging policy.
- `event_flush_interval`, `PersistenceConfig::user_data`, `spawn_agent`, workflow pause and resume, event subscriptions, and operator notes (`post_note`, `notes_by_name_only`, `control_folder`).

See [Python bindings](../arko_workflows/INDEX.md#python-bindings).

### Persisted data (arko_workflows)

- Checkpoints have no format version. Their optional fields default and unknown fields are ignored, so older checkpoints load, including those that hold their tasks inline. The next checkpoint writes those tasks as task versions.
- A checkpoint without a run ID skips the run-ID check. One without a cost ledger resumes with nothing spent (`budget_spent` is not read). One without `notes` (written before notes existed, or by a run without any) resumes with none.
- Checkpoints may refer to task files that earlier versions wrote beside them (`agents/<task id>.json`). Those files are read when referenced and are not deleted by retention.
- `Failed` tasks with the reason `Task cancelled by user.` load as `Cancelled`.
- A graceful stop is saved as `"cause": "Requested"` with a `stop` field (`kind`, `reason`) beside it, and stopped runs' records carry `stopped_by`. Versions from before graceful stops ignore both and read the stop as a cancellation. Checkpoints from those versions load without stop marks.
- An individual stop records `stopped_by` with an `intent` (`retire` or `relaunch`). During shutdown the live checkpoint includes it on the active run. Older records load without intent. Older readers ignore it.
- `resume_from` refuses a missing or unreadable task file, another workflow's checkpoint, a run-ID mismatch, and a checkpoint-only memory tier.
- While event-log writes fail, up to 64 MiB of events stay buffered for the next write. Older ones are dropped with a warning.

### Example binaries (arko_workflows)

#### `basic_workflow`

This example takes no flags. It uses `LLMClient::from_env()` and the default `ApproveAll` policy. Supply `configs/architect.json` and `configs/coder.json` (not shipped) and an existing `./my-project` directory relative to the current directory. The budget is $5 with a warning at $4.

#### `deepcoder`

| Flag | Default | Notes |
|---|---|---|
| `--workspace`, `--spec` | Required | |
| `--state-dir` | `<workspace parent>/.arko-deepcoder-runs/<name>-<time>-<id>` | Must be outside the workspace. One already holding a run is refused without `--resume`. Persistence is on unless `--ephemeral`. |
| `--resume PATH` | New run | A checkpoint file, or a run directory. Its directory is the state directory. The workspace and specification must match the run's. Conflicts with `--ephemeral`. |
| `--budget` | 50.0 | Warning at 80%. |
| `--max-minor-corrections`, `--max-efficiency-corrections`, `--max-final-corrections` | 20, 3, 4 | The library's verifier caps are 3, 2, and 3. |
| `--shell-timeout-seconds`, `--shell-output-bytes` | 1800, 65,536 | |

`deepcoder` configures only OpenAI (the `OPENAI_OAUTH_*` variables, then the Codex `auth.json`, then `OPENAI_API_KEY`), auto-approves every tool, and asks `ask_user` questions at the terminal. Its agents use `LLMErrorPolicy::PauseAndAwaitApproval`, so a failed model request goes straight to the workflow's automatic recovery. It declares Linux and macOS only, so `build` fails on other hosts. See the [DeepCoder README](../arko_workflows/examples/deepcoder/README.md).

#### `forge`

For a new run, set `--output` to a new or empty directory. Supply a use case through
`--use-case`, `--use-case-file`, or the terminal. Agents use the installed Claude Code
CLI by default. `--backend api` uses `ANTHROPIC_API_KEY`.

The architect uses `claude-opus-5-5` at xhigh effort. Up to `--max-active-calls`
(default 4) explorers use `claude-sonnet-5-5` at high effort. `--involvement` accepts
`clarify` (one batch of questions) or `none`. `--trial-runs` allows live runs of the
new workflow and defaults to 0.

The state directory (`~/.arko/forge/runs/...`) holds the settings, so `--resume <state dir>`
takes no other flags. Lessons go to `~/.arko/forge/lessons.md`. See the [forge README](../arko_workflows/examples/forge/README.md).

#### `complete_workflow`

`--data-dir` is required. `--dry-run` builds and checkpoints without
credentials or model requests. `--resume` restores a checkpoint. `--owner` supplies the
answer to the writer's user question. See [Complete workflow example](#complete-workflow-example).

#### `runctl`

`runctl` makes no model requests and reads no credentials.

- `note RUN_DIR TEXT` (or `--file PATH`) appends a standing operator note for every
  agent in the persisted run. Without `control_folder()` it exits with status 1. The
  workflow posts the note at the next turn boundaries or on resume. Select recipients
  with `--to a,b` or `--except c`. Use `--once` for one-time delivery and
  `--from-agent NAME` or `--from-host` to change the source.
- `status RUN_DIR` shows runs, spending, and recent notes from the latest checkpoint
  and control-folder notes not yet posted.
- `stop RUN_DIR --agent NAME` (or `--run ID`) asks a live workflow to stop only the
  selected runs. Each gets 600 seconds to wrap up (`--wrap-up SECS` or `--now` to
  skip wrap-up). Runs retire unless you pass `--relaunch`. `--reason TEXT` gives
  the message to the runs.

See [Operator notes](../arko_workflows/INDEX.md#operator-notes) and [Stopping one agent run](../arko_workflows/INDEX.md#stopping-one-agent-run).

#### `index_benchmark`

Each subcommand takes `--out DIR`. The CLI uses the `arko_index_cli` beside the
binary unless you pass `--index-cli` to `prepare`, `prepare-variants`, `generate`, or `run`.

- `prepare` fetches the repositories pinned in `repos.json`, makes them read-only,
  and builds their arko_index indexes.
- `generate` uses writer and verifier agents with a terminal unless you pass
  `--writer-tools index`. `assemble` rebuilds the task set without agents.
- `prepare-variants` takes `--variants FILE` and builds one index per variant and
  repository using the variant's `index2` flags.
- The remaining subcommands are `validate`, `run`, and `report`.

Agents use `--model` (default `gpt-6-astra:xhigh`) in Fast mode. Use `--no-fast`
for standard mode. Repeat `--codex-home` for ChatGPT account failover in order of
preference. `--mock` runs every role against a local scripted model.

The `run` defaults are `--arms A,B`, `--samples 1`, `--concurrency 24`,
`--max-output-bytes 16384`, `--command-timeout 120`, `--max-shell-calls 80`,
`--max-input-tokens 8000000`, `--attempt-timeout-minutes 60`, and `--max-attempts 3`.
Resume with `--name`. A signal or a `STOP` file requests a graceful stop. See the [benchmark README](../arko_workflows/examples/index_benchmark/README.md).


## arko_index

arko_index splits source trees into chunks with context headers. It uses tree-sitter for 53 languages and a bounded fallback for other UTF-8 text. Search offline with BM25 or supply an embedder for dense and hybrid search. Durable watchers report chunk changes. The library makes no network calls or model requests and reads no credentials. It is independent of the other arko crates. The examples use arko_ai for Voyage.

See [arko_index README](../arko_index/README.md) · [arko_index reference](arko_index-reference.md) · [arko_index languages](arko_index-languages.md) · [arko_index tests and evaluation](arko_index-evaluation.md)

### Map (arko_index)

Use `bench_v1` for chunking and polling, `search` and `index2` for the two index formats, and `watch2` on Linux for inotify. The `dense`, `vector`, and `hybrid` modules cover embeddings, vector storage, and lexical, dense, and hybrid search. The crate root re-exports file selection types and `threads()`.

| Item | What it is | Code | Docs |
|---|---|---|---|
| `bench_v1::Options` | `max_bytes` limits source bytes per chunk (default 4,096, minimum 4). Rendered chunks are limited to 24,000 bytes. `front_matter_description` (default `false`) adds the front matter's description to Markdown scopes. | `arko_index/src/bench_v1.rs` | [Boundaries and identities](arko_index-reference.md#boundaries-and-identities) |
| `bench_v1::Chunk`, `SourceSpan`, `CHUNK_FORMAT` | A chunk, with `id`, `path`, `start_byte`, `end_byte`, `start_line`, `end_line`, `language`, `symbol_path`, `kind`, `token_estimate`, `scope` (enclosing definitions or Markdown headings, metadata only, added in format 2), and `header()`. | `arko_index/src/bench_v1.rs`, `arko_index/src/headers.rs` | [Context headers](arko_index-reference.md#context-headers) |
| `bench_v1::chunk_str`, `chunk_file` | Chunk one text (under a given path) or one file. | `arko_index/src/bench_v1.rs` | [Chunking](arko_index-reference.md#chunking) |
| `bench_v1::chunk_str_with_metadata`, `chunk_file_with_metadata`, `FileChunks`, `FileMetadata` | Also returns Markdown metadata (front matter and MDX import/export lines). Chunk format 3 excludes this region from the chunks. | `arko_index/src/bench_v1.rs`, `arko_index/src/front_matter.rs` | [arko_index languages](arko_index-languages.md#markdown-and-mdx) |
| Languages and rules | Detects 53 languages by extension and file name. Each grammar has a rules table in `rules/tables.rs` based on `tags.scm` where available. | `arko_index/src/languages.rs`, `arko_index/src/rules/` | [arko_index languages](arko_index-languages.md) |
| `bench_v1::chunk_dir[_with]`, `chunk_dir_each[_with]`, `chunk_dir_map[_with]` | Chunks selected files in path order. Collect results, stream them to a sink, or map them on worker threads. Output is identical at any thread count. The `_with` variants take `FileRules` and return a `Report`. | `arko_index/src/bench_v1.rs`, `arko_index/src/par.rs` | [Chunking](arko_index-reference.md#chunking) |
| `FileRules` | `respect_ignore` (`false`), `exclude`, `include` (gitignore patterns, empty), and `validate()`. | `arko_index/src/files.rs` | [File selection](arko_index-reference.md#file-selection) |
| `Report`, `Skipped`, `SkipReason` | Indexed and skipped entries, skip reasons, per-source ignore counts, and warnings. For example, a parser failure warns that the file was chunked as plain text. Use `summary()` or `notable(limit)` for an overview. | `arko_index/src/files.rs` | [File selection](arko_index-reference.md#file-selection) |
| `threads()` | Returns `ARKO_INDEX_THREADS` or the number of CPUs available to the process. | `arko_index/src/par.rs` | [Environment variables](arko_index-reference.md#environment-variables) |
| `search::index[_with]`, `search::search`, `search::outline` | Search loads the entire JSON index (`index.json`) and returns up to ten hits. | `arko_index/src/search.rs` | [Search](arko_index-reference.md#search) |
| `index2::index[_with]`, `index2::build`, `BuildOptions`, `index2::search`, `index2::dense_info`, `BuildStats` | A disk index with bounded build memory. `CURRENT2` identifies the published generation. Search reads only postings for query terms. Results match `search` unless built with `lexical_scope`. With `BuildOptions::dense`, `build` publishes the generation before embedding chunks. Set `DenseBuild::embed_later` to defer embedding to `index2::embed`. | `arko_index/src/index2.rs` | [Search](arko_index-reference.md#search) |
| `index2::embed`, `index2::status`, `IndexStatus`, `dense::EmbedState`, `dense::StopSignal` | Each request commits vectors for the current generation while search remains available. A new generation supersedes the old one. After a stop or crash, embedding resumes from the cache. Stops include a reason. `status` reports coverage, state, and progress for the current generation. | `arko_index/src/index2.rs` | [Embedding runs](arko_index-reference.md#embedding-runs) |
| `dense::Embedder`, `ModelDescriptor`, `HashEmbedder`, `DenseConfig`, `DenseBuild`, `EmbedStats`, `render`, `render_with`, `EmbedText` | Provider embedding interface, model identity (cache key), offline test embedder, per-index settings (`dense.json`), build settings and statistics, and the text and parts to embed. | `arko_index/src/dense/` | [Dense and hybrid search](arko_index-reference.md#dense-and-hybrid-search) |
| `dense::local::LocalEmbedder`, `LocalModel`, `Precision`, `Device`, `Placement`, `MODELS` | `local-embed` runs CodeRankEmbed (default) or Jina's code model in pure Rust on the CPU. Models are pinned by commit and SHA-256. CPU precision defaults to int8 with optional f32. GPU execution requires `local-embed-cuda` or `local-embed-gpu` and supports f32, f16, and bf16. | `arko_index/src/dense/local/` | [arko_index local embeddings](arko_index-local-embeddings.md) |
| `vector::VectorStore`, `CaprockStore`, `StoreConfig`, `Quantization`, `VectorIndex`, `Filter` | The Caprock store supports upserts, deletes, filtered top-k queries, and atomic saves. Filter by language or path prefix (whole components only). It scans int8 codes by default and rescores at full precision. Options include f32 codes and Vamana graphs. Embedding runs update one store per model and settings combination in place. | `arko_index/src/vector.rs` | [Dense and hybrid search](arko_index-reference.md#dense-and-hybrid-search) |
| `hybrid::search`, `SearchRequest`, `Mode`, `Fusion`, `SearchResults` | Lexical, dense, or hybrid search of one generation. Supports filters, headers, and query tokens. Fusion defaults to reciprocal rank fusion. | `arko_index/src/hybrid.rs` | [Dense and hybrid search](arko_index-reference.md#dense-and-hybrid-search) |
| `bench_v1::Delta` | `sequence`, `added`, `removed` (IDs), `changed`. | `arko_index/src/bench_v1.rs` | [Watchers](arko_index-reference.md#watchers) |
| `bench_v1::open_watch[_with]`, `Watcher` | The polling watcher (any platform), with `next_change`, `ack`, `snapshot`, `flush`, `report`, `rules_changed`. | `arko_index/src/watch.rs` | [Watchers](arko_index-reference.md#watchers) |
| `watch2::Watcher2` | Linux watcher based on inotify, metadata reconciliation, a record store, and a write-ahead journal. Methods include `open[_with]`, `next_change`, `next_change_to`, `ack`, `report`, `rules_changed`, `file_count`, and `stats`. | `arko_index/src/watch2.rs` | [Watchers](arko_index-reference.md#watchers) |
| `bench_scan[_with]` | Prints scan timings on Unix. | `arko_index/src/scan.rs` | [Command line](arko_index-reference.md#command-line) |
| Parsing | Mesquite implements tree-sitter 0.25.10 in pure Rust. It and the grammar crates need no C compiler. | `arko_index/src/syntax.rs`, `arko_index/build.rs` | [Parsing](arko_index-reference.md#parsing) |

### Defaults (arko_index)

- By default the walk indexes all regular files under the root, including hidden and gitignored files. It excludes `.git` files and directories, state directories, and directories with a valid `CACHEDIR.TAG` except the root. Only `respect_ignore` enables ignore files. The walk never reads them above the root.
- The walk reports and skips binary, non-UTF-8, and unreadable entries and entries with undecodable names. It doesn't follow symbolic links.
- `max_bytes` defaults to 4,096. Search returns up to ten hits. Chunking, `index2`, and `watch2` use all available CPUs. The reorder window holds 32 MB of source per thread. The CLI sets a 256 MB postings budget for `index2`.

**Embeddings**

Dense search is optional (`BuildOptions::dense` defaults to `None`). Use `--embed` in the CLI. The index stores the selected model in `dense.json` for subsequent CLI builds.

| Setting | Default | Options |
|---|---|---|
| CPU | int8 (`Precision::Int8`), `threads()` workers, 8,192 tokens per forward pass | Enable `local-embed`. Longer texts use 8,192-token windows. |
| GPU | f32, 4,096 padded tokens per forward pass | Enable `local-embed-cuda` or `local-embed-gpu`. `Device::Auto` places f32 on CUDA or a discrete wgpu GPU when available. Select f16 or bf16 explicitly. |
| Build | Lexical search is available before embedding. `build` waits for embeddings (`DenseBuild::embed_later` defaults to `false`). | The `index2` CLI embeds in the background unless you pass `--wait-embeddings`. |
| Token cap | `DenseBuild::max_tokens` defaults to `None` | A cap applies to each embedding run. |
| Vectors | Flat scan of int8 codes with full-precision rescoring | `Quantization::F32` and `VectorIndex::Graph` |
| `SearchRequest` | Lexical, ten results, 50 hybrid candidates per side, reciprocal rank fusion (k = 60, weights 1), no filter | CLI `search2` defaults to hybrid if the index has embeddings. |
| Render version 1 | Path, scope, and trimmed source (`EmbedText::PathScopeSource`) | Lexical search indexes path and source. Add `BuildOptions::lexical_scope` to index scope too. |

Local CPU and GPU features are off by default. `Device::Auto` uses the CPU for int8.

### Persisted data (arko_index)

Each state directory contains `.arko-index-state` and `report.json`. Other files depend on the operation:

| Operation | Files |
|---|---|
| `search` | `index.json` |
| `index2` | `CURRENT2`, `index2-*` generations, `.index.lock`, and `.embed.lock`. With embeddings, each generation also has `dense.json`, `vkeys.dat`, `vhash.dat`, and `embed.spool` until embedding completes. |
| Builds with embeddings and embedding runs | `vectors-<digest>/`, `dense.json`, `embed-cache/`, and `embed-progress.json`. The examples keep local model files in the Hugging Face cache. |
| `open_watch` | `watch.json` |
| `Watcher2` | `watch2.snap`, `watch2.recs.N`, and `watch2.wal` |

Chunk JSON format 2 adds `scope` and omits it when empty. Format 1 loads with an empty scope. A watcher reports a chunk that gains a scope as `changed` once. Format 3 adds `FileMetadata` lines for Markdown front matter to `chunk` output.

Markdown scopes start with the front matter title or first `# H1`. By default they omit the description (`Options::front_matter_description` is `false`).

arko_index doesn't guarantee on-disk compatibility between versions. It can't read the SQLite databases of the older version that used models for chunking. A watcher reuses its parse cache only if `max_bytes` and the engine digest match. The digest covers the crate version, chunking sources, and locked tree-sitter versions. Otherwise the watcher re-chunks without reporting spurious changes.

### Example CLI (arko_index)

Run `cargo run --release -p arko_index --example arko_index_cli -- COMMAND`. The `arko_index_cli` commands are `chunk`, `outline`, `index`/`search`, `index2`/`search2`, `embed`, `status`, `watch`, `watch2` (Linux), and `bench-scan` (Unix).

- Commands that walk a tree accept `--respect-ignore`, `--exclude PATTERN`, `--include PATTERN`, `--report FILE`, and `--front-matter-description`.
- `index2` also accepts `--lexical-scope`, `--embed MODEL` (Voyage, `local[:NAME][:PRECISION]`, or `hash`), `--dimensions`, `--embed-text`, `--embed-config`, `--quantize`, `--vector-index`, `--max-embed-tokens`, and `--no-embed`. It returns when lexical search is ready unless `--wait-embeddings` is set. The background process ends with its owner (`--owner-pid PID`). The default owner is the session leader on Unix and the parent on Windows.
- `embed STATE_DIR` embeds in the foreground (`--max-embed-tokens`, `--owner-pid`). `status STATE_DIR` prints coverage and progress.
- `watch` and `watch2` accept `--index INDEX_STATE_DIR` and `--lexical-scope` to rebuild and embed an index as files change.
- `search2` accepts `--mode`, `--limit`, `--candidates`, `--fusion`, `--rrf-k`, `--lexical-weight`, `--dense-weight`, `--path-prefix`, `--language`, and `--text`.

`dense_live_check` evaluates retrieval with Voyage (spends tokens) or a local model. `local_embed_bench` measures local throughput and index size. See [Command line](arko_index-reference.md#command-line).

## Across crates

**Timeouts**

Model requests have no total deadline. The client waits as long as the connection
stays open. Limit gaps in streamed data with `LLMClient::with_stream_idle_timeout`
or `LLMRetryConfig::stream_idle_timeout_ms`.

| Operation | Default |
|---|---|
| Connect | 30 seconds |
| OAuth refresh | 60 seconds |
| `arko_agents` host tool timeout | 20 minutes |
| `wait_for_message` | 270 seconds for a 5-minute cache lifetime |
| Workflow cancellation grace period | 30 seconds |

Terminal waits have their own cap. A graceful stop's optional wrap-up and the
`StopAwareCommand` grace periods (10 s, then 5 s after `SIGTERM`) apply only after a
stop begins. Wrap-up is off by default.

**Recovery and tool calls**

- `arko_ai` can resend a ChatGPT OAuth request once after HTTP 401. It refreshes an
  expired token or, for another 401, checks the credential store for newer tokens.
  `arko_agents` handles model-call retries and pauses at plan limits. `arko_workflows`
  answers those pauses automatically by default.
- `arko_ai::Error::kind` classifies a failure independently of its retry class
  (for example, `Authentication`, `ContextOverflow`, or `Billing`). `arko_agents` records
  the kind on recovery pauses, failures, and `ErrorEncountered`. `arko_workflows`
  exposes it in `AgentResult::failure_kind`, `AgentPause::ErrorRecovery`, and hook
  metadata (`error_kind`). By default no kind stops the whole workflow.
- `arko_workflows` distillers skip outputs over their own model's limit. After
  distillation the `arko_agents` overflow guard shortens results only when the next
  request would exceed the input limit. Otherwise the provider decides and the guard
  handles any reported overflow. Per-agent and per-tool caps are optional.
- By default a standalone agent asks for approval except for `ask_user` and
  `close_questions`. A workflow defaults to `ApproveAll`. The workspace path policy
  covers only parameters marked as paths. It doesn't confine terminal, MCP, or
  command tools.

**Credentials, costs, and saved data**

- Caching is on by default. Each conversation has its own cache key.
- `LLMClient::from_env` and `EmbeddingClient::from_env` read environment credentials.
  `WorkflowBuilder` doesn't. arko_index needs none. The Python workflow binding
  uses `LLMClient::from_env()`.
- Budgets and task totals use `UsageInfo::billed()`. ChatGPT OAuth subscription calls
  add zero billed cost but keep the list-price estimate in `total_cost`.
- `BudgetExceededPolicy::Pause` holds an over-budget agent before its next request.
  The `arko_agents` hook `TurnContextSource::hold_request` reports cause
  `BudgetExceeded`. Host-started runs return `AgentPaused`. Nested runs wait for
  `Workflow::set_budget`. If the host can't raise the budget live, stop on
  `budget_blocked()` or `AgentPaused` and resume later with a higher budget.
  Use `Cancel` for a hard stop.
- Task files, checkpoints, event logs, and request traces can contain full
  conversations and use default file permissions. New serialized fields have
  defaults. Unknown fields are ignored. See each crate's persisted-data section for
  migration rules. arko_index doesn't guarantee compatibility of index or watcher
  state across versions.

## Complete workflow example

[`complete_workflow.rs`](../arko_workflows/examples/complete_workflow.rs) combines explicit agent configuration, built-in tools,
memory, messaging, completion verification, tool-result distillation, persistence,
and resume. Use `--dry-run` to validate the setup and write a checkpoint without
credentials. Run live with ChatGPT OAuth or restore a checkpoint with `--resume`.
The comments identify defaults and explicit settings.
