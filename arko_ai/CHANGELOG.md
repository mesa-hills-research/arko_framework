# Changelog

## 0.7.0 (2026-12-18)

- Gemini Helium (`gemini-helium`) is available through Google and Antigravity. The Gemini API takes every thinking level from `Minimal` to `XHigh` and defaults to `High`.

### OpenAI routes

An `LLMClient` can hold both a ChatGPT login and an OpenAI API key. Use
`Model::with_openai_route` to choose one for a model. Requests fail if that route lacks
credentials. Account failover stays on the ChatGPT route.

- The last OpenAI builder sets the default route for models that don't specify one. Call
  `with_openai_default_route` last to choose it, or `set_openai_default_route` at runtime. To add credentials without
  changing the default, use `set_openai_route_client` or `set_chatgpt_accounts`.
- `max_input_tokens`, `prompt_cache_lifetime`, `uses_chatgpt_oauth`, and
  `refresh_openai_oauth_token_if_expiring_for` use the model's route. Call `pin_openai_route`
  to keep the same route across several calls even if the default changes.
- `OpenAIClient` checks the model's route against the credentials for each request before
  sending anything, including uploads and catalog requests.

### Breaking changes

- `Model` literals need `openai_route`. Set it to `None` for the previous behavior. Old
  conversations load with `None` and serialize as before.
- Builders and `set_openai_client` now replace only the route for the credentials you pass.
  `from_env` loads both routes and prefers the ChatGPT login. `update_openai_auth` fails
  with `Error::MissingApiKey` if the route has no client.
- OAuth methods, `daybreak_models`, and `CodexAuthFile::sync` use the login even when the
  API key is the default. `sync` can save rotated tokens in this case.
- Account lists now apply the sending `LLMClient` clone's trace, hook, originator, and
  User-Agent per request. Direct calls to `ChatGptAccounts::check_now`, `read_usage`, and
  `ChatGptAccount::client` use the original account settings.
- `OpenAIClient::is_chatgpt_oauth` returns without waiting for an ongoing refresh.
  `LLMClient::openai_uses_chatgpt_oauth` and `is_openai_chatgpt_oauth` are deprecated.
  They report only the default route.

## 0.6.0 (2026-12-15)

### Audio and video

Use `Content::attachment` with a `Media::Recording` to send audio or video.

- GPT-6.3 Astra takes inline audio with an API key or ChatGPT login. With an API key and
  no function tools, it can read MP4, MOV, MKV and WebM video. OpenAI keeps each upload for 24 hours.
  With an image store, saved conversations keep one copy of each frame and audio clip
  returned by OpenAI. If audio exceeds the request limit, Arko leaves out older clips first
  and names them in the request and log.
- Gemini accepts recordings inline. If the request would exceed 20 MB, Arko uploads the
  largest recordings to the Files API and waits for Google to process them. Google keeps
  uploads for 48 hours. The same client can reuse them for 47 hours.
- OpenRouter accepts audio and video when the model's catalog entry lists those inputs.
  Arko limits requests with recordings to 100 MB including base64 data. If necessary,
  Arko replaces the oldest clips with text naming each one in the request and the log.
  The conversation keeps the originals.

### Breaking changes

- Matches on `Content` must handle `Audio` and `Video`. `Image` is an alias for `Media` and now
  has a `Recording` variant.

## 0.5.2 (2026-12-14)

### ChatGPT OAuth

- `Daybreak::set_for_model` turns Daybreak on or off for one OpenAI model. `set_enabled` sets
  the default for models without their own setting. `enabled_for` gives a model's choice and
  `model_settings` lists the exceptions. `LLMClient::daybreak_models` lists the models offering
  Daybreak on the ChatGPT login the next request would use.

## 0.5.1 (2026-12-11)

### Models

- GPT-6.3 Astra, at GPT-6.2 Astra's prices and limits, with 922K input of a 1.05M context, 128K
  output, image input and Fast mode at twice the price. It takes low, medium, high, xhigh and max
  effort, and its requests send the system prompt as a developer message at the start of the
  input, as GPT-6.2's do. It has no pro reasoning mode, so an API-key request with
  `openai_reasoning_mode` set to `Pro` fails with `Error::InvalidRequest`.
  `Model::openai_gpt_6_3_astra` builds it and `Model::is_openai_gpt_6_3_astra` tells it apart.

### ChatGPT OAuth

- GPT-6.3 Astra has a 272,000-token window on the ChatGPT login, which a host can raise to
  872,000, and takes Fast mode there, as Codex's catalog gives it.
- Daybreak's catalog request names Codex 0.177.1, where it named 0.174.0, since the catalog
  lists GPT-6.3 Astra only for Codex 0.177.0 and later. The other models keep their windows.

## 0.5.0 (2026-12-04)

### ChatGPT OAuth

- A model's context window on ChatGPT OAuth can be raised, as Codex's `model_context_window`
  raises it, up to the `max_context_window` of its Codex catalog entry (872,000 tokens for
  GPT-5.6 and GPT-6 models). `chatgpt_oauth_window(id)` gives the default and the maximum. A
  window set on `LLMClient::chatgpt_windows()`, which every clone shares, applies to
  `LLMClient::max_input_tokens` (and so to the overflow guard) and to the window responses
  report. Requests are unchanged, because the backend takes no window. The windows come from the
  catalog bundled with Codex 0.174.0, the version the Daybreak catalog request names.

### Errors

- OpenAI's `cyber_policy` error has its own kind, `ErrorKind::CyberPolicy`.
- A provider's error reads as what failed, its code and HTTP status, and the provider's own message
  once, such as "OpenAI refused the request (cyber_policy): This content was flagged for possible
  cybersecurity risk. ...". It read "Provider error (status None, code Some("cyber_policy")): OpenAI
  stream error: <message>: <the body's JSON>". The message is taken from `error.message`, a flat
  event's `message`, the first of Gemini's `errors`, Voyage AI's `detail` or an OAuth error's
  `error_description`, the first that isn't blank. A body that isn't JSON shows as it came.
  `ProviderError::message` still holds the whole body, and classification is unchanged.
- A refusal reads "The request was refused by the model: ..." (or "by a safety classifier", "by
  a content filter"), where it read "Model refused the request: refused by model: ...".

### Daybreak

- Daybreak, OpenAI's broader access for authorized cybersecurity work, is asked for as Codex asks
  for it. A request on the ChatGPT login names `access_programs.cyber` from the programs the
  login's Codex model catalog lists for the model: Daybreak Blue (else Daybreak Red) while Daybreak
  is on, `standard` while it's off, and nothing when the catalog says nothing of the model. While
  Daybreak is on, a model that lists programs but no Daybreak one is refused before its request is
  sent, with `Error::DaybreakUnavailable` ("Daybreak isn't available for gpt-6-astra on this
  ChatGPT login, so the request wasn't sent. Turn Daybreak off, or choose a model that offers
  it.").
- Turn it on or off with `LLMClient::daybreak().set_enabled`, which every clone and every account
  of the client goes by. Until then nothing changes, and no catalog is fetched.
  `LLMClient::prefetch_daybreak_catalogs` fetches each login's catalog in the background, and
  `Daybreak::unconfirmed` says each model a request went without Daybreak for while it was on.
- The catalog (`GET {base}/models?client_version=0.174.0`) is fetched the first time a request
  needs it, kept five minutes, fetched again when a response's `X-Models-Etag` names another
  version, and given at most five seconds. Each login's fetch is shared by the requests that need
  it meanwhile, without a lock held while they wait. A fetch that fails leaves the programs
  unknown, or keeps the last catalog's, which then still names `standard` but never Daybreak.

### Breaking changes

- `Error` has a `DaybreakUnavailable` variant, so an exhaustive `match` on it needs an arm for it.
- `GenerationConfig` has a new public field, `openai_daybreak`, so struct literals break.

## 0.4.1 (2026-12-03)

### TLS

- Requests offer the hybrid post-quantum key exchange X25519MLKEM768 first, then X25519, P-256
  and P-384, so a recorded session can't be decrypted by breaking X25519 alone. Servers without
  the hybrid group still connect with X25519. rustls uses the aws-lc-rs provider, since ring has
  no ML-KEM. Tokenizer downloads from the Hugging Face Hub (feature `http`) still offer only
  classical key exchange, since hf-hub builds rustls with ring.

### Antigravity

- `antigravity::quota_reached` reads agy's message for a reached plan quota ("Individual quota
  reached. … Resets in 4h30m50s.") and the time until the reset, as `QuotaReached`.
  `turn_failure` gives that message as the turn's failure also when the turn's earlier model calls
  reported usage, where before it took the message for the reply.

## 0.4.0 (2026-11-25)

### Models

- Gemini 4 Neon, with a 1,048,576-token window and 65,536 output tokens per synchronous response.
  It costs $3 per million input tokens and $15 per million output tokens, and $0.15 for cached
  input. It thinks at low, medium, high or xhigh, and at high when a request names no level.
  `Model::supports_gemini_xhigh_thinking` is true for it, as for Hydrogen.

### Antigravity

- `Provider::Antigravity` models run in the installed Antigravity CLI (`agy`, 1.5.14 or later) on
  the user's Google plan. `Model::antigravity(model)` runs a model there with its limits and list
  prices. `Model::list(Provider::Antigravity)` gives Gemini 4 Neon, Argon and Hydrogen, Gemini 3.8
  Flash, Claude Opus 5.5, Claude Sonnet 5.5 and GPT-OSS 120B (medium), and `antigravity_family`
  names the model to select in the CLI. `LLMClient` takes no requests for them, since arko_agents
  runs them.
- The `antigravity` module drives the CLI. `AcpClient` speaks ACP with `agy acp`, starts a session
  or resumes one an earlier process saved in the same profile (`new_session`, `resume_session`),
  and turns off the CLI's auto-update on every launch. `Profile` writes the private profile that
  gives the CLI the host's system prompt and tools in place of its own, and `prompt_digest` tells
  whether a saved session started with the same prompt. `RelayHost` serves the host's tools on
  127.0.0.1 to connections that give the session's token, and `run_relay` is the helper the
  profile starts as the CLI's MCP server. When the CLI falls back to its default agent, the
  profile's hooks (`run_gate`, `run_tripwire`) refuse every tool but the host's and record it
  (`Profile::tripped`).
- `check_sign_in` finds the CLI and checks its version and sign-in. `plan_usage` reads the plan's
  usage windows (`agy -p /usage`), and `plan_usage_report` turns them into a `PlanUsage` of
  `SubscriptionPlan::Antigravity`, with every model group in `PlanUsage::antigravity_groups`.

### Context size

- `UsageInfo::context_tokens` and `ModelCallUsage::context_tokens` hold the conversation's size
  after a call where it differs from the call's input, as for a CLI that makes several requests
  for one prompt. `context_size()` gives it, or the input when it isn't set, and
  `with_context_tokens` sets it. `ModelCallUsage` figures its share of the window from it. A sum
  of records has none, and records saved before it load without it.

### Breaking changes

- `Provider` and `SubscriptionPlan` have an `Antigravity` variant, so an exhaustive `match` on
  either needs an arm for it. `SubscriptionPlan::ALL` holds three plans.
- `UsageInfo`, `ModelCallUsage` and `PlanUsage` have new public fields (`context_tokens`, and
  `antigravity_groups`), so struct literals break.

## 0.3.1 (2026-11-18)

### Prompt caching

- `PromptCacheLifetime::longest_wait` gives the longest an agent may wait before its next request
  and still find its prompt cached. It is the lifetime less a margin of a tenth of it, at least
  `prompt_cache::MIN_CACHE_MARGIN` (30 seconds). That is 4 min 30 s for a 5-minute cache, 27 min
  for 30 minutes and 54 min for an hour. An unknown lifetime, or caching off, gives the 5-minute
  cache's.

## 0.3.0 (2026-11-18)

### Models

- GPT-6.2 Sol and GPT-6.2 Astra, with 922K input of a 1.05M context, 128K output, image input and
  Fast mode at twice the price. They take low, medium, high, xhigh and max effort. Their requests
  send the system prompt as a developer message at the start of the input, as Codex does, since
  GPT-6.2 bills top-level instructions uncached on every request.
- Gemini 4 Carbon, Argon and Hydrogen, with a 1,048,576-token window and 65,536 output tokens per
  synchronous response. Carbon and Argon cost $2 per million input tokens and $10 per million
  output tokens through 2026-11-30, and $4 and $20 from 2026-12-01. Hydrogen costs $1.50 and
  $7.50. They think at low, medium or high, and Hydrogen also at xhigh.
- Over ChatGPT sign-in, the input limit follows each model's window in Codex's catalog. It is
  500,000 tokens for GPT-6.2 Sol, GPT-6.1 Sol and GPT-6.1 Terra, and 272,000 for the others.
  `chatgpt_oauth_max_input_tokens` gives it for a model ID.

### Breaking changes

- `GeminiThinkingLevel` has the new level `XHigh` and is `#[non_exhaustive]`, so a `match` on it
  needs a `_` arm.
