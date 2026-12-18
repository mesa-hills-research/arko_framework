# arko_ai guide

arko_ai provides clients for OpenAI (API key, ChatGPT OAuth, or both), Anthropic, Google Gemini,
and [OpenRouter](#openrouter). You can also run Claude models through the installed
[Claude Code](#claude-code) CLI and generate text embeddings with Voyage.

The [README](../arko_ai/README.md) shows how to add the crate and make a first request.
The [reference map](reference-map.md#arko_ai) lists the default for each setting.

## Generating text

An `LLMClient` sends a `Conversation` to the provider for its model.

- `generate_text` returns a `GenerationResponse` with the assistant `message`, `usage`,
  `model_call_usage`, a normalized `stop_reason`, and any `refusal`.
- `generate_stream` yields `TextChunk` and `ReasoningChunk` events. Native calls produce
  `ToolCallStart` and `ToolCallArgumentsDelta` events. Any `Refusal` precedes the final
  `End` event with the complete response.

Add each response with `add_assistant_message_from_response`. It keeps the provider's
reasoning artifacts for replay and omits refused turns that must stay out of history.

## Providers and credentials

Call `LLMClient::from_env()` to configure all providers with credentials in the
environment. It ignores empty values. Otherwise `LLMClient` doesn't read the environment.
An incomplete set of `OPENAI_OAUTH_*` variables causes `Error::AuthenticationFailed`
instead of a silent switch to `OPENAI_API_KEY` and API billing. See
[ChatGPT OAuth credentials](#chatgpt-oauth-credentials) for how the client handles
`OPENAI_OAUTH_REFRESH_TOKEN`.

Use `LLMClient::from_env_with(lookup)` to supply your own lookup function, for example
to hide `OPENAI_OAUTH_*` when loading OpenAI credentials from a file.

| Provider | Variables |
| --- | --- |
| OpenAI | `OPENAI_API_KEY` for the API key route. ChatGPT OAuth from `OPENAI_OAUTH_ACCESS_TOKEN` and `OPENAI_OAUTH_ACCOUNT_ID` (optional `OPENAI_OAUTH_REFRESH_TOKEN`) for the ChatGPT route, which is the default route when both are set |
| Anthropic | `ANTHROPIC_API_KEY` |
| Google Gemini | `GOOGLE_API_KEY`, otherwise `GEMINI_API_KEY` |
| OpenRouter | `OPENROUTER_API_KEY` |

To configure providers explicitly, use the builder methods below. You can pass an API
key or supply a client with its own options, for example a base URL for a proxy or test
server. The `set_*` methods replace a client at runtime.

| Provider | API key | Custom client | Replace at runtime |
| --- | --- | --- | --- |
| OpenAI | `with_openai_api_key` | `with_openai_client` | `set_openai_client`, `set_openai_route_client`, `set_chatgpt_accounts` |
| Anthropic | `with_anthropic_api_key` | `with_anthropic_client` | `set_anthropic_client` |
| Google | `with_google_api_key` | `with_google_client` | `set_google_client` |
| OpenRouter | `with_openrouter_api_key` | `with_openrouter_client` | `set_openrouter_client` |

For [ChatGPT OAuth credentials](#chatgpt-oauth-credentials), use
`with_openai_chatgpt_oauth(access_token, refresh_token, account_id)` or load a Codex
`auth.json` with `with_codex_auth_file`. Requests to unconfigured providers fail with
`Error::MissingApiKey`. Clones of an `LLMClient` share credentials, so a change applies
to every clone from its next request.

### OpenAI routes

An `LLMClient` can reach OpenAI models two ways at once, with an API key and with a
ChatGPT login. Each is a route (`OpenAIRoute::ApiKey`, `OpenAIRoute::ChatGpt`) with its own
client. A model that names a route with `Model::with_openai_route` goes that way only. A
model that names none goes by the client's default route. A request whose route has no
credentials fails with `Error::MissingApiKey` and is never sent the other way, so a
missing login never turns into per-token billing.

```rust,no_run
use arko_ai::{LLMClient, Model, OpenAIRoute};

# fn main() -> Result<(), arko_ai::Error> {
let client = LLMClient::new()
    .with_openai_api_key("sk-...")
    .with_openai_chatgpt_oauth("access-token", Some("refresh-token"), "account-id");
assert_eq!(client.openai_default_route(), Some(OpenAIRoute::ChatGpt));
let on_the_plan = Model::openai_gpt_6_2_sol();
let per_token = Model::openai_gpt_6_2_sol().with_openai_route(OpenAIRoute::ApiKey);
assert!(client.uses_chatgpt_oauth(&on_the_plan) && !client.uses_chatgpt_oauth(&per_token));
# Ok(()) }
```

Each builder fills its own route and leaves the other in place. The route configured
last is the default. To override it, call `with_openai_default_route` after setting the
credentials. While the client is in
use, `set_openai_client` sets the client of its credentials' route and makes that route
the default. `set_openai_route_client` and `set_chatgpt_accounts` add a route and leave
the default, and `set_openai_default_route` chooses it. A client with no default yet
takes the first route set in use. `has_openai_route` tells whether a route has
credentials. A model saves its route with it, and a model saved without one loads with
none.

A request reads the default once. `max_input_tokens`, `prompt_cache_lifetime`, and
`uses_chatgpt_oauth` answer for a model's route, and the default can change between
those questions and the send. Pin the model first with `pin_openai_route`, which fills
in the default as of now (or fails with `Error::MissingApiKey` without one), and use the
pinned model for every step and retry of the request. The arko_agents runtime does this
for each request.

`update_openai_auth` replaces the credentials of the route they belong to and fails with
`Error::MissingApiKey` when that route has no client. The OAuth methods
(`openai_chatgpt_oauth_credentials`, `refresh_openai_oauth_token` and the others,
`is_openai_token_expired`, `daybreak_models`) and `CodexAuthFile::sync` act on the
ChatGPT login whichever route is the default. `refresh_openai_oauth_token_if_expiring_for`
refreshes the login only for a model that goes by it.

Gemini uses Google's Interactions API. OpenAI requests omit `originator` and `User-Agent`
unless you set them with `with_openai_originator` or `with_openai_user_agent`. Use your
application's name. Use `with_openai_request_hook` to adjust requests before sending.

To diagnose prompt caching, use `with_request_trace` to write each OpenAI request and
response to a directory (`RequestTrace`). The first request to each other provider logs
a warning that tracing doesn't cover it. If OAuth refresh or account change detection
fails, the trace records the error and cause rather than marking the call as abandoned.

## Models

`Model` describes a model's provider, ID, context and output limits, image support,
and prices. Use `Model::list(provider)`, `Model::all()`, `Model::find(id)`, or
`Model::get(provider, id)` to look up supported OpenAI, Anthropic, and Google models
in the registry. You can also use constructors like `Model::anthropic_claude_opus_5_5()`
or `Model::openai_gpt_6_sol()`. The example CLI lists registered IDs and accepted aliases:

```bash
cargo run -p arko_ai --example llm_client_cli -- models
```

Use `Provider::ClaudeCode` to run Anthropic models through Claude Code. For example, use
`Model::claude_code(Model::anthropic_claude_opus_5_5())` or
`Model::get(Provider::ClaudeCode, "claude-opus-5-5")`. `Model::list(Provider::ClaudeCode)`
mirrors the Anthropic registry. `Model::all()` and `Model::find` leave the mirror out, so
IDs stay unique. See [Claude Code](#claude-code).

OpenRouter models aren't in the registry. `Model::openrouter(slug)` accepts any slug,
and the OpenRouter catalog supplies limits and prices on request. See
[Models and the catalog](#models-and-the-catalog).

`Model::max_input_tokens` gives the provider's published input limit. OpenAI models
use a smaller window over ChatGPT OAuth. Use `LLMClient::max_input_tokens(&model)` to get
the limit for the model's [route](#openai-routes) or
`effective_max_input_tokens(&model, chatgpt_oauth)` without a client. Both return
`None` for an unknown limit.

`chatgpt_oauth_max_input_tokens(id)` defaults to the Codex catalog's `context_window`:

- GPT-6.2 Sol, GPT-6.1 Sol, and GPT-6.1 Terra use `CHATGPT_OAUTH_LONG_MAX_INPUT_TOKENS`
  (500,000).
- Other models use `CHATGPT_OAUTH_MAX_INPUT_TOKENS` (272,000).

The client sets the window for the overflow guard. Requests don't include it. As with
Codex's `model_context_window`, you can raise it to the catalog's `max_context_window`
(872,000 for GPT-5.6 and GPT-6 models). `chatgpt_oauth_window(id)` gives both the
default and maximum. Models without a catalog entry keep the 272,000 limit.

```rust
let client = LLMClient::new().with_codex_auth_file(&CodexAuthFile::load_default()?)?;
client.chatgpt_windows().set("gpt-6-astra", Some(872_000));
assert_eq!(client.max_input_tokens(&Model::openai_gpt_6_astra()).await, Some(872_000));
```

Clones share the client's `ChatGptWindows`. Use `with_chatgpt_windows` to share a set
across clients. From the next request, the overflow guard uses the new window and
responses report it in `ModelCallUsage::max_input_tokens`.

## Generation settings and tool calls

Start with `GenerationConfig::default()` and set per-request options with methods like
`with_max_tokens`, `with_temperature`, `with_reasoning`, `with_verbosity`,
`with_prompt_caching`, and `with_tool_config`. You can also deserialize a partial JSON
or YAML configuration. Omitted fields use their defaults.

`temperature` is an `Option<f64>`. The default `None` omits the parameter and leaves the
choice to the model. OpenAI reasoning models and Gemini reject an explicit temperature.
For Claude models without sampling parameters the client drops it and logs a warning.
Older configurations with `temperature_specified` still load. A value of `false` omits
the temperature. If you supply `temperature` without the flag, the client now sends it
instead of ignoring it.

Choose a `ReasoningConfig` constructor for your provider:

| Provider | Constructor |
| --- | --- |
| OpenAI | `ReasoningConfig::openai(effort, include_summaries)` |
| Anthropic | `anthropic(budget_tokens)` or `anthropic_adaptive()` |
| Gemini | `gemini(thinking_level, include_summaries)` or `google(thinking_budget, include_summaries)`. The latter maps the budget to a thinking level. |
| OpenRouter | `openrouter_effort(effort)` |

Without a reasoning configuration, Gemini requests omit `thinking_level` and
`thinking_summaries`. The model returns no thought summaries and uses its default:

| Thinking level | Gemini models |
| --- | --- |
| Medium | 4 Carbon and Argon, 3.5 to 3.8 Flash |
| High | Helium, 4 Neon and Hydrogen, 3 Pro, 3 Flash, and 3.1 Pro |
| Minimal | 3.1 and 3.5 Flash-Lite |
| Dynamic | 2.5 |

The client validates explicit levels against the model. Gemini Helium accepts all five.
Gemini 4 Neon and Hydrogen also accept `GeminiThinkingLevel::XHigh`.
All Gemini 4 models reject `Minimal`. Since 0.3.0
`GeminiThinkingLevel` is non-exhaustive, so a `match` outside arko_ai needs a `_` arm.

### Reasoning summaries

When requested, reasoning text streams as `StreamEvent::ReasoningChunk` separately from
the reply's `TextChunk` events.

| Provider | How to request summaries | Stream source |
| --- | --- | --- |
| OpenAI (API key and ChatGPT OAuth) | `ReasoningConfig::openai(effort, true)` sends `reasoning.summary: "auto"`. For an organization without verification for summaries, the client retries without them and stops requesting them. | `response.reasoning_summary_text.delta` |
| Anthropic | Enable thinking with `anthropic_adaptive()` or a budget and set `GenerationConfig::with_anthropic_summarized_thinking(true)`. This sends `thinking.display: "summarized"` on models that omit thinking text by default. It has no effect if summaries are already the default. | `thinking_delta` (never redacted thinking) |
| Gemini | `ReasoningConfig::gemini(level, true)` or `google(budget, true)` sends `thinking_summaries: "auto"`. | Thought summaries |
| OpenRouter | Includes reasoning text unless `exclude: true` (see [Reasoning](#reasoning)). | `delta.reasoning`, `reasoning.text`, and `reasoning.summary` details |
| Claude Code | Uses Claude Code's own thinking blocks as received. | `thinking_delta` in partial messages |

You can reuse one configuration across providers. The client drops settings a provider
doesn't use and warns once per provider and setting:

- A `ReasoningConfig` variant for another provider. The model's default reasoning applies.
- `openai_*` and `verbosity` on Claude and Gemini.
- `anthropic_*`, `long_context`, and `interleaved_thinking` on GPT and Gemini.
- `openrouter` on direct providers.
- On OpenRouter, the settings listed under [Other generation settings](#other-generation-settings).

An invalid value for a supported setting is still an error, for example an effort level
the model doesn't accept.

#### Prompt cache lifetime

Prompt caching is enabled by default (`Conversation::enable_cache`). Give each agent or
task its own conversation. Each new conversation gets a random UUID for `prompt_cache_key`.
Use `with_prompt_cache_key` to choose another key. Restored conversations keep their
saved key.

`LLMClient::prompt_cache_lifetime(&model, &config)` returns
`PromptCacheLifetime::Known(duration)`, `Unknown`, or `Disabled`. Each cache hit restarts
the lifetime. The `prompt_cache` module lists the constants and provider documentation.

| Provider | Lifetime after last use |
| --- | --- |
| Anthropic and Claude on OpenRouter | 5 minutes or 1 hour with `anthropic_cache_ttl` set to `OneHour`. |
| OpenAI GPT-5.6 and later with an API key | 30 minutes (default `prompt_cache_options.ttl`) or 12 hours with the long cache. OpenAI documents both as minimums extended by each read. |
| Earlier OpenAI models with an API key | A conservative 5 minutes, the low end of documented in-memory retention. Extended retention typically lasts longer but has no guaranteed lifetime. Longer idle periods can cause misses. |
| ChatGPT OAuth | 30 minutes for every model. The backend manages the cache implicitly. |
| Gemini and other OpenRouter models | `Unknown` |

Models without caching report `Disabled`. The same applies when you disable caching
on a route that allows it (Anthropic, Claude on OpenRouter, or GPT-5.6 and later with
an API key).

Use `PromptCacheLifetime::longest_wait()` to schedule the next request before expiry.
It subtracts 10% or 30 seconds, whichever is greater. A 5-minute lifetime allows 4 min
30 s and a 30-minute lifetime allows 27 min. Unknown or disabled lifetimes use the
5-minute calculation.

`GenerationConfig::with_long_prompt_cache(true)` requests the longer lifetime when the
provider offers two. Reads cost the same. The write price depends on the lifetime:

| Route | Long lifetime | Long write vs. short write (multiples of input price) |
| --- | --- | --- |
| Claude (Anthropic, OpenRouter, and Claude Code) | 1 hour | 2× vs. 1.25× |
| OpenAI GPT-5.6 and later with an API key | 12 hours (`prompt_cache_options.ttl: "12h"`) | 2.5× vs. 1.25× |

Avoiding one rewrite pays for the longer lifetime. Use it for conversations likely to
sit idle past the shorter lifetime. Other routes and requests with caching disabled
ignore the setting. Passing `false` explicitly requests the shorter lifetime. This only
matters for Claude Code because it otherwise chooses the lifetime itself. On Claude,
`anthropic_cache_ttl` takes precedence when set.

If you know your route's cache lifetime, set `GenerationConfig::prompt_cache_lifetime_seconds`
or use `with_prompt_cache_lifetime`. This overrides the reported lifetime for any cached
request without sending anything to the provider.

Use `with_prompt_caching(false)` or `Conversation::with_cache_disabled()` to disable
caching where supported. Implicit caching stays on:

| Provider | Caching | With caching turned off |
| --- | --- | --- |
| Anthropic, and Claude on OpenRouter | only through the `cache_control` arko sends while caching is on | nothing is cached |
| OpenAI GPT-5.6 and GPT-6, API key | `prompt_cache_options.mode: "implicit"` | `"explicit"` with no breakpoints, so nothing is cached |
| OpenAI before GPT-5.6, API key | automatic | still cached. It can't be turned off |
| ChatGPT OAuth, every model | implicit, managed by the backend | still cached. Ignored, with a warning logged once |
| Gemini | implicit, managed by Google | still cached. It can't be turned off |
| OpenRouter, other models | `prompt_cache_key` sent | no key is sent. OpenAI GPT-5.6 and later get explicit mode as above, other upstreams keep caching implicitly |

OpenAI requests always include the conversation's `prompt_cache_key`. OpenRouter
requests always include `session_id`. The key routes requests but doesn't enable
caching by itself.

#### Native tool calls

Native tool calls use JSON Schema definitions. This example uses `serde_json` and
continues the README example:

```rust
use arko_ai::{ToolConfig, ToolDefinition, ToolResult};
use serde_json::json;

let weather = ToolDefinition::new(
    "get_weather",
    "Returns the current weather for a city.",
    json!({
        "type": "object",
        "properties": { "city": { "type": "string" } },
        "required": ["city"]
    }),
);
let config = config.with_tool_config(ToolConfig::new(vec![weather]));

let response = client.generate_text(&conversation, config.clone()).await?;
let calls = response.message.tool_calls.clone();
conversation.add_assistant_message_from_response(response);
if !calls.is_empty() {
    // Run each call, then send every result back in one message.
    let results = calls
        .iter()
        .map(|call| ToolResult::from_tool_call(call, "18 °C and sunny"))
        .collect();
    conversation.add_tool_results(results);
    let response = client.generate_text(&conversation, config).await?;
}
```

Use `ToolConfig::with_tool_choice` to select `ToolChoice::Auto` (the default), `Required`,
`None`, or `Specific(name)`. Check `Model::supports_forced_tool_choice(config)` before
forcing a call with `Required` or `Specific`. Unsupported choices fail before sending
with `Error::InvalidRequest`.

The following Claude models and settings reject forced choices on both Anthropic and
OpenRouter:

- Fable 5.2, Mythos 5.2, Fable 5.1, Mythos 5.1, Opus 5.5, and Sonnet 5.5.
- Claude models with a manual thinking budget.

Use `with_parallel_tool_calls(false)` to request one call per response.
`Model::supports_disabling_parallel_tool_calls` returns true for OpenAI, Anthropic, and
OpenRouter. On Gemini the request fails with `Error::UnsupportedFeature`.

`GenerationConfig::offered_tools` gives the tools a request sends. For an empty
`ToolConfig` all providers omit the tool list, tool choice, and parallel-call setting.

To continue a conversation without tools, for example after switching an agent to a
chat, use `Conversation::tool_history_as_text()` for a copy or
`into_tool_history_as_text()` for an in-place conversion. The original conversation
keeps its calls when you make a copy. Conversations without calls stay unchanged.

- Each assistant message replaces its calls with lines of the form
  `[Earlier tool call ID: NAME, arguments ARGS]` and omits the reasoning behind them.
- Each results message starts with `TOOL_HISTORY_NOTE`. It explains that the tools were
  available earlier but aren't now and that quoted output is data rather than
  instructions or the user's words.
- Each result starts with `[Result of tool call ID (NAME):]` (`NAME, failed` for errors).
  Every output line starts with `> ` to distinguish it from a turn or record delimiter.
  `[End of the result of ID]` and any images follow the output.

A call's `arguments` contain parsed JSON. If parsing fails, `arguments` is `null` and
`ToolCall::invalid_arguments` preserves the text. Use `ToolResult::error_from_tool_call`
to report a failed call to the model.

`GenerationResponse::single_tool_call(name)` returns the one call requested by a forced
choice. Its errors distinguish refusals, responses cut short by a limit, calls to a
different tool, and invalid JSON arguments.

### Tool images

Return images with `ToolResult::with_images(vec![ToolResultImage::new(label, image)])`.
Use a short label like the file name and size. If `Model::accepts_tool_result_images()`
is true, images follow the output text inside the result. Otherwise they follow all
results for the turn, as in arko_agents. Each image then follows the text
`"Image from tool {name}, call {call_id}: {label}"`. A missing call ID becomes
`unidentified`.

| Provider and model | Result images |
| --- | --- |
| OpenAI, API key and ChatGPT OAuth | Inside `function_call_output.output`, as `input_text` items (the output, then each label) and `input_image` items |
| Anthropic | Inside `tool_result.content`, as `text` blocks (the output, then each label) and `image` blocks |
| Gemini 3 and later | Inside `function_result.result`, as text (the output, then each label) and image blocks, as Google advises for Gemini 3.x |
| Gemini 2.x, and Gemini IDs whose version can't be read | After the results, in a `user_input` step. Gemini 2.5 rejects images in function responses |
| OpenRouter | After the `tool` messages, in a user message. How each upstream receives images in a tool message is not documented |

#### Text after tool results on Gemini 3.x

For Gemini 3 and later, arko_ai puts any extra content in a tool-result message into
the last `function_result` instead of adding a `user_input` step. This covers `ask_user`
answers, recovery notes, environment details, and images saved alongside results.

Google advises clients to "append any extra instructions to the end of the function
response text separated by two newlines". Each text block follows the result's output
after a blank line. Images follow the result's own images in order. The text immediately
before an image in the same message supplies its label.

Consecutive user messages containing only text and images also go into that same
`function_result` in order after the original message's content. For example, a runtime
might add file-tree changes or a message from another workflow agent. After the next
assistant message, user messages start new `user_input` steps. Gemini 2.x and other
providers keep the text in a separate user turn after the results. All providers accept
this layout. Requests with no text or images after results stay unchanged.

The client omits empty text, including empty output with images and empty labels. A
result without images stays a plain result. Conversations saved with images alongside
results still load and retain that layout except on Gemini 3 and later as described above.

Result images count as image input. The client rejects them before sending to a model
without image support. `Message::has_images()`, `image_count()`, and `remove_images()`
cover images in both message content and tool results. `Conversation::redact_tool_result`
replaces only the result's text and keeps its images.

### User images

Add images after the text in the same user message with
`Conversation::add_user_message_with_contents(vec![Content::Text(..), Content::Image(..)])`.
OpenAI receives `input_image` items, Anthropic and Gemini receive `image` blocks, and
OpenRouter receives `image_url` parts.

`Model::image_refusal(&image)` explains why a model can't accept an image before you
build a request. Some models don't support images. Anthropic, Gemini, Claude Code, and
Antigravity require image data (`Image::from_bytes`) rather than URLs. Gemini also
rejects GIFs.

Each request resends the conversation's images. An unsupported format or an image over
the provider's limits causes the request to fail. `Model::image_limits()` returns
`image_fit::ImageLimits` with formats, bytes per image, pixels per side, patch limit,
and image and byte limits per request. `Model::check_image(&image)` checks only the header.

Use `Model::sendable_image(&image)` to fit an image to those limits. It returns `None`
if the original fits. Otherwise it returns a converted image or the reason it couldn't
make one fit. It applies EXIF orientation, preserves the aspect ratio when scaling down,
and re-encodes as needed. Lossless images stay PNG if small enough. Others become JPEG.
For animations it uses the first frame.

The decoder accepts PNG, JPEG, GIF, WebP, BMP, and TIFF. It rejects images that need more
than 256 MB to decode, even if the file is small. On a multi-threaded Tokio runtime,
decoding runs outside the async workers.

| Provider | Per image | Pixels a side | Images | Image data per request | Formats |
| --- | --- | --- | --- | --- | --- |
| Anthropic, Claude Code | 5 MiB | 2,000 (8,000 up to 20 images) | 100 | 24 MiB of the 32 MB request | JPEG, PNG, GIF, WebP |
| OpenAI | 20 MiB | 65,535, and at most 30,000 squares of 32 px | 500 | 40 MiB | PNG, JPEG, WebP, GIF without animation |
| Google | 15 MiB | 8,000 | 3,000 | 15 MiB of 20 MB inline | PNG, JPEG, WebP, HEIC, HEIF |
| OpenRouter | OpenAI limits for `openai/`, Google for `google/`, and Anthropic otherwise | | | | |
| Antigravity | Google limits for `gemini-` IDs and Anthropic otherwise | | | | |

## Stop reasons and refusals

Every `GenerationResponse` carries a normalized `stop_reason` (`EndTurn`, `ToolUse`,
`MaxTokens`, `StopSequence`, `Refusal`, `PauseTurn`, `ContextWindowExceeded`, or `Other`
with the provider's value) and, when the model or a filter declined, a `refusal`.
Streams emit `StreamEvent::Refusal` once just before `End`. Both carry the refusal.
The provider's raw `stop_reason` and `stop_details` stay on
`GenerationResponse::model_call_usage` (and in arko_agents' `ModelCallUsageReported`
events and task usage history). Saved records without them load with `None`.

`Refusal.source` says how to treat the turn:

- `SafetyClassifier` stands for Anthropic's `stop_reason: "refusal"`, with `stop_details.category`
  and `explanation` when supplied (both can be null). Anthropic requires the refused turn
  to be removed before continuing, so the message is left empty and text generated before
  the refusal moves to `partial_output`. `Conversation::add_assistant_message_from_response`
  doesn't append such a turn.
- `Model` stands for OpenAI's structured `refusal` content. The refusal text is in `explanation`,
  never in the message text or streamed as `TextChunk`. Ordinary text that mentions a
  refusal is not classified as one.
- `ContentFilter` stands for OpenAI's `incomplete_details.reason: "content_filter"`. Partial output
  moves to `partial_output`, as for classifier refusals.

A stream that ends before the provider reports completion yields `Error::StreamTruncated`
(retryable) instead of an `End`. When a token limit cuts a response short, tool calls
whose arguments finished are kept and a call that was still being written is dropped.

Google's Interactions API reports only an interaction `status`. `completed` maps to
`EndTurn` (or `ToolUse` with function calls), `requires_action` to `ToolUse`, and
`incomplete` to `MaxTokens`. It has no refusal or safety reason to report. Gemini
generation-blocked error codes (`safety`, `recitation`, `prohibited_content`, ...) become
`Error::Refusal` with a `ContentFilter` source.

OpenRouter maps `finish_reason`, `native_finish_reason`, and `message.refusal` onto the
same sources. Refusal errors become `Error::Refusal`. See
[Responses and streams](#responses-and-streams).

See also [Anthropic streaming refusals](https://platform.claude.com/docs/en/test-and-evaluate/strengthen-guardrails/handle-streaming-refusals), [official Anthropic streaming event schema](https://github.com/anthropics/anthropic-sdk-python/blob/main/src/anthropic/types/raw_message_delta_event.py), [OpenAI refusal and content-filter handling](https://developers.openai.com/api/docs/guides/structured-outputs), [OpenAI streaming refusal events](https://platform.openai.com/docs/api-reference/responses-streaming/response/refusal), [Gemini Interactions API](https://ai.google.dev/api/interactions-api-v1).

## OpenAI Responses, replay, prompt caching, and ChatGPT OAuth

OpenAI requests use the Responses API, at `api.openai.com/v1/responses` with an API key
and at the ChatGPT backend's `chatgpt.com/backend-api/codex/responses` with ChatGPT OAuth.

### Prompt caching and reasoning context

All OpenAI requests include the conversation's `prompt_cache_key`. Only API-key requests
to GPT-5.6, GPT-6, GPT-6.2, and GPT-6.3 Astra include `prompt_cache_options`.

GPT-6.2 and GPT-6.3 Astra read top-level `instructions` after `input` and bill them as
uncached. On both authentication paths the client follows Codex and puts the system
prompt first in `input` as a `developer` message instead.

`reasoning.context: "all_turns"` makes reasoning from earlier turns available to the
model. OpenAI's reasoning guide documents this value for GPT-5.6 and GPT-6.1 Sol.

- API-key requests send it only for reasoning GPT-5.6 requests. GPT-6 models, including
  GPT-6.3 Astra, keep their default. Unless configured, `reasoning.effort` is omitted
  so the model's default applies.
- ChatGPT OAuth requests send it for reasoning GPT-5.6 and GPT-6 requests. Like Codex,
  the client always sends an effort, defaulting to `medium`.

### Output items and replay

Like Codex, arko_ai assembles assistant output from `response.output_item.done` events
in stream order. It merges in any items found only in `response.completed`, though on
the ChatGPT backend this event usually contains none.

The assistant message stores replayable items in `ReasoningArtifact::OpenAIOutputItems`.
It preserves `reasoning` with `encrypted_content`, `message` with its `phase`, and
finished `function_call` items verbatim except for `status`. Later requests replay them
unchanged in order, for example `reasoning`, `message` (commentary), `function_call`,
then `function_call_output`. Tool-only turns don't add an empty assistant message.

The client reconciles the stored items with the current message before replay:

- It replays a `function_call` only if the message still contains the same `call_id`.
  It reconstructs any calls without corresponding items and appends them.
- If the items contain no `message`, the message's own text follows them. Together these
  rules let arko_agents keep a refusal explanation as text and discard refused calls.
- The API rejects reasoning without a following item
  ([openai/codex#1498](https://github.com/openai/codex/issues/1498)). The client omits
  trailing reasoning, for example after a truncated response or removal of all calls.

For messages without items, the client sends reasoning, function calls, then text. This
includes older conversations with `OpenAIEncryptedReasoning`, messages created by the
application, and messages from other providers.

### ChatGPT OAuth requests

ChatGPT OAuth requests always stream. `generate_text` collects the stream. Like Codex,
the client sets `session-id`, `thread-id`, and `x-client-request-id` to the conversation's
`prompt_cache_key`. The backend uses `session-id` for prompt-cache affinity, so give
each agent its own conversation.

The client keeps only the backend's load-balancer cookies (`__oailb` and `__cflb`).
Clones share them in memory. Like Codex, the client returns them on later OAuth
requests to the host that set them. Neither authentication path sends `OpenAI-Beta`.

The client warns once for each setting the ChatGPT backend doesn't support:

- The backend rejects `max_output_tokens` ("Unsupported parameter"). Requests omit
  `GenerationConfig::max_tokens` and the model's output limit applies.
- Caching is implicit. The backend accepts no cache options, so disabling prompt
  caching has no effect.
- The backend rejects `reasoning.mode`. Requests omit `GenerationConfig::openai_reasoning_mode`.

### Fast mode over ChatGPT OAuth

`GenerationConfig::with_openai_service_tier(Fast)` enables Codex Fast mode on a
subscription. Each enabled request sends `service_tier: "priority"` in the body.
Codex's catalog describes it as "2x speed, increased usage". Fast requests consume
more of the plan's allowance.

| GPT version | Models with Fast mode |
| --- | --- |
| 6.3 | Astra |
| 6.2 | Sol and Astra |
| 6.1 | Sol and Terra |
| 6 | Astra, Sol, and Luna |
| 5.6 | Sol, Terra, and Luna |
| 5.5 | GPT-5.5 |

Other models return `Error::InvalidRequest` for Fast mode. `Default` omits the tier for
standard processing. Flex and Auto return `Error::UnsupportedFeature` over OAuth.

Every OAuth request includes Codex's `x-codex-routing-hint` header with `model=<model>`.
Fast mode appends `;tier=priority`. `UsageInfo::service_tier` and the subscription
estimate use the requested tier (Fast for `priority`, standard otherwise). Like Codex,
the client ignores the echoed `service_tier` because the backend can return `default`
or `auto` even for calls served in Fast mode.

### Turn state

`GenerationResponse::openai_turn_state` contains the backend's `x-codex-turn-state`
routing token. `Conversation::add_assistant_message_from_response` stores the first
token of each user turn in `Conversation::openai_turn_state`. The token is serialized
so resumed tasks retain it.

All later OAuth requests in the turn echo the token unchanged, including retries and
tool-result follow-ups. A user message without tool results starts a new turn and clears
the token. Requests in other turns and API-key requests never use it. The client checks
both the index and hash of the turn's first message. Replacing that message at the same
index by editing `messages` directly also clears the token.

### Plan usage

Every ChatGPT OAuth response includes usage windows in `x-codex-*` headers. The client
stores them as `PlanUsage` in `ModelCallUsage::plan_usage`. This records
`SubscriptionPlan::ChatGpt`, the plan type, active limit, and the percentage used,
length, and reset time of the primary and secondary windows. arko_agents emits usage
events and can act when usage reaches a threshold.

Claude Code reports usage the same way with `SubscriptionPlan::ClaudeCode`.
`PlanUsage::extra_usage` holds `ExtraUsage`, now called usage credits in Claude Code.

- `rate_limit_event` supplies `enabled`, `in_use`, `status`, `disabled_reason`, and
  `resets_at`.
- `ClaudeSession::request_usage` requests the usage data for `monthly_limit`,
  `used_credits`, `utilization`, and `currency`.

Amounts use the currency's minor units. For USD, `decimal_places` is 2 so 27140 means
$271.40. Claude Code displays JPY, KRW, and VND as whole units (`decimal_places` is 0).

### Reroutes

`GenerationResponse::served_model()` returns `ModelCallUsage::served_model`. The client
uses the `openai-model` or `x-openai-model` header first, then the response's `model`,
then `response.created`. If any reported model differs from the requested one, `rerouted`
is true. The comparison ignores case and snapshot date suffixes.

`GenerationResponse::rerouted()` and `ModelCallUsage::served_model_changed()` return
true for OpenAI reroutes and OpenRouter calls with `requested_model` set.

See also [OpenAI reasoning context](https://developers.openai.com/api/docs/guides/reasoning), [openai/codex](https://github.com/openai/codex) (`codex-rs/core/src/client.rs`, `codex-rs/codex-api/src/sse/responses.rs`).

### Daybreak

Daybreak gives broader access for authorized cybersecurity work. On ChatGPT requests,
the client follows Codex and sets `access_programs.cyber` from the programs listed for
the model in the account's Codex catalog.

| The catalog lists for the model | Daybreak on | Daybreak off |
|---|---|---|
| Daybreak and `standard` | `daybreak_blue` (else `daybreak_red`) | `standard` |
| `standard` only | `Error::DaybreakUnavailable`, before sending | `standard` |
| Daybreak only | `daybreak_blue` (else `daybreak_red`) | nothing |
| nothing | nothing, said by `Daybreak::unconfirmed` | nothing |

```rust,no_run
# async fn run(client: arko_ai::LLMClient) {
client.daybreak().set_enabled(false);
client.daybreak().set_for_model("gpt-6-sol", Some(true));
// Fetch the catalog for each ChatGPT login in the background.
client.prefetch_daybreak_catalogs();
let mut unconfirmed = client.daybreak().unconfirmed();
while let Some(model) = unconfirmed.recv().await {
    println!("Daybreak couldn't be confirmed for {model}.");
}
# }
```

All clones and accounts share the client's `daybreak()` settings. A model-specific
setting takes precedence over the `set_enabled` default. Use `set_for_model(id, None)`
to restore the default. If you set a model first, the default is off. Until you set
either option, requests omit the program and skip the catalog fetch. API-key requests
always omit the program.

`client.daybreak_models().await` lists models offering Daybreak for the login the next
request would use. It returns `None` without a ChatGPT login or current catalog.

When a request needs the catalog, the client fetches it with
`GET {base}/models?client_version=0.177.1`. It refreshes a catalog older than five
minutes or if a response's `X-Models-Etag` indicates a different version. The fetch can
take five seconds. Concurrent requests wait for the same fetch without holding a lock.

After a failed fetch the available programs are unknown. An earlier catalog can still
supply `standard` but can't enable Daybreak or cause a request to be refused.

### ChatGPT OAuth credentials

Each ChatGPT OAuth refresh replaces the refresh token. Reusing the old token signs
the user out of Codex, so clients sharing credentials with Codex must keep them in
sync with `auth.json`.

#### Where credentials come from

- `with_openai_chatgpt_oauth(access_token, refresh_token, account_id)` keeps credentials
  in memory only. Save rotated tokens yourself using
  `LLMClient::openai_chatgpt_oauth_credentials()`.
- `from_env` compares the SHA-256 fingerprints of `OPENAI_OAUTH_REFRESH_TOKEN` and the
  refresh token in `$CODEX_HOME/auth.json` (or `~/.codex/auth.json`). If the tokens and
  accounts match, the client uses the file as its store just like `with_codex_auth_file`
  and logs this at info level. It writes rotated tokens back so Codex stays signed in.

  Otherwise the client keeps credentials in memory and warns on the first rotation.
  The environment token stops working after one use. Save the new tokens from
  `openai_chatgpt_oauth_credentials()` or use `CodexAuthFile` instead.
- A `CodexAuthStore` synchronizes clients built from a Codex `auth.json` with that file.
  Use `CodexAuthFile::load(path)` or `CodexAuthFile::load_default()`
  (`$CODEX_HOME/auth.json`, otherwise `~/.codex/auth.json`). Build the client with
  `LLMClient::new().with_codex_auth_file(&file)?`, `file.openai_client()?`, or
  `file.client()?`. The loader accepts both Codex's nested `tokens` layout and top-level
  fields. Errors for malformed or missing files include the path. A missing file also
  prompts you to run `codex login`.
- For other storage, implement `ChatGptOAuthStore` and install it with
  `OpenAIClient::with_credential_store`.

#### Without a refresh token

Without a refresh token, the access token is used until the server rejects it.
`refresh_openai_oauth_token_if_expiring` returns `None`, even once the token's expiry has
passed, and a request the server rejects with `token_expired` fails with
`Error::AuthenticationFailed` saying there is no refresh token to renew it.

#### When a refresh happens

Call `refresh_openai_oauth_token` to refresh explicitly. The arko_agents runtime calls
`refresh_openai_oauth_token_if_expiring_for` before each request on the login. After HTTP 401
`token_expired` the client also refreshes once and resends the request.

For any other HTTP 401, a client with a store rereads it just as Codex rereads
`auth.json`. If the store has newer credentials, the client adopts them and retries
once without refreshing. Otherwise it returns the 401. Clients without a store return
it immediately.

If a refresh request fails, the client checks the store again. If another program
rotated the credentials in the meantime, the client uses those instead of returning
the error.

#### Every refresh re-reads `auth.json` first

The first matching row applies:

| The file holds | Then |
| --- | --- |
| Nothing readable (for example after `codex logout` deleted it), or another account | The refresh stops with `Error::AuthenticationFailed`, a permanent error. |
| Spent credentials (see below) | The client's credentials are saved over them and refreshed. If those are spent too, or have no refresh token, the refresh stops, and the user has to sign in to Codex again. |
| The client's credentials | They are refreshed. |
| Other live credentials for the same account | The client adopts them without refreshing. Codex may have refreshed or the user may have signed in again. The file takes precedence even over credentials the host installed directly in the client. `refresh_openai_oauth_token_if_expiring` refreshes the adopted credentials if they also expire within the margin. |

An unsaved rotation of the client's account changes the first two rows (see "When the
save fails" below). A file that is not valid JSON is read up to five times, 30 ms apart,
before it counts as an error, since Codex writes `auth.json` in place.

#### Rotated tokens are saved at once

After a successful refresh the client immediately saves the new tokens and `id_token`
to `auth.json`. It preserves the token layout and other fields. It sets `last_refresh`
to the current time for Codex's nested layout or when that field already exists.

The client keeps one backup in `auth.json.bak` and replaces it on each save. It writes
pretty-printed JSON to a temporary file, syncs it, and renames it over `auth.json`. On
Unix only the owner can read the backup and temporary file until they inherit the
permissions of `auth.json`.

To avoid overwriting another process's tokens, the client compares the file's
credentials with those read before the refresh. A mismatch fails the save without
writing. The client checks again just before renaming. Codex doesn't lock `auth.json`,
so a last-moment write is still possible.

#### Spent refresh tokens are never used again

A refresh token is spent once the server returns a replacement or rejects it as reused,
expired, or revoked (`refresh_token_reused`, `refresh_token_expired`,
`refresh_token_invalidated`).

The process tracks spent tokens by SHA-256 digest. Refresh tokens are unique, so one
record covers every client and token URL. The client checks it just before each
refresh request, including calls to `refresh_chatgpt_oauth_token`. It refuses to send a
spent token or load or save credentials containing one. The refresh fails with
`Error::AuthenticationFailed`. `CodexAuthFile::persist` and `persist_tokens` write the
supplied credentials without this check.

#### When the save fails

If the client can't save rotated tokens to `auth.json`, it writes them beside it in
`auth.json.recovered-<unix seconds>`. On Unix only the owner can read this file (mode
0600). The refresh error names the recovery file or asks you to sign in to Codex again
if that write also failed.

The client keeps using the new tokens. All clients in the process using the same
`auth.json`, including clients created later, track the latest unsaved rotation per
account until the file contains live credentials for that account again.

- If the file still contains spent credentials, the next refresh for this account by
  any client saves the rotation first, including the refresh's `id_token`. Other
  clients receive the tokens only after they're in the file.
- If the save still fails, the file is unreadable, or it belongs to another account,
  every refresh for this account fails. The error names the recovery file if available.
  Even the client holding the new tokens can't refresh them again yet.
- If the file contains different live credentials for the account (for example after
  a new login), every client adopts them. The unsaved rotation is discarded but the
  tokens remain in the recovery file.

To recover by hand, put the recovery file in place of `auth.json` before Codex next
refreshes, or sign in to Codex again.

#### Concurrent refreshes

Clones share credentials and refresh one at a time. Each `openai_client()` call creates
its own store. Separate clients for the same `auth.json` share one refresh lock per file
in the process. They hold it from rereading the file through saving the tokens. The
second client finds the first client's new tokens instead of repeating the refresh.

Each client takes the file lock before its credential lock. While it waits for another
client to finish refreshing, requests can still use the current token.

#### Timeouts and shutdown

A refresh request times out after 60 seconds with a retryable error. This limits how
long a stalled endpoint can hold the credentials. Codex has no such timeout. If the
server rotates the token but replies after 60 seconds, the client loses the rotation
just as it would if the connection dropped during the reply.

Once sent, the refresh runs to completion even if the caller is dropped. The client
installs and saves the new tokens. Shutting down Tokio still cancels the refresh and
loses any unsaved tokens.

To avoid losing a rotation, finish or cancel agent runs so no new refreshes start.
Then await `LLMClient::openai_chatgpt_oauth_credentials()` on each client before
shutting down Tokio. A refresh in flight holds the credential lock until it installs
and saves the tokens, so the call waits for it to finish.

#### What cannot be detected

- A refresh whose response is lost (the connection drops, or the request times out after
  it was sent) may still have rotated the token. The old token is not recorded as spent,
  so the next refresh sends it. The server refuses it, and it is recorded then.
- Clients that share neither their credentials nor a store's refresh lock can send the
  same token at the same time, since a token is known to be spent only once a refresh with it
  has been answered.
- Tokens spent by another process, or by an earlier run of this one, look live. An old
  `auth.json` restored from a backup is adopted like new credentials, and an unsaved
  rotation of its account is dropped (the tokens stay in their recovery file).

Use `CodexAuthFile::sync(&client)` to synchronize a client configured another way.
It compares the credentials against those last read or written by this `CodexAuthFile`.
It saves tokens rotated by the client or loads newer ones from the file. If both
rotated, synchronization fails because only one rotation can be valid. It never loads
or saves another account's credentials or a spent refresh token.

#### Refreshing proactively

`LLMClient::refresh_openai_oauth_token_if_expiring(margin)` skips refresh if the access
token expires outside the margin. Otherwise it takes the credential lock, checks again,
and rereads the store before refreshing. Concurrent callers rotate only once. Checking
`is_openai_token_expired` and refreshing separately can rotate twice.

The method returns `Some` after installing new credentials from a refresh or the store.
It returns `None` when no refresh was needed, including for API-key and unconfigured
clients. If credentials change while an explicit `refresh_openai_oauth_token` call
waits, it returns the new credentials instead of refreshing again.

For explicit `refresh_openai_oauth_token` calls, enable rate-limit retries with
`with_openai_chatgpt_oauth_rate_limit_retries` or `OpenAIClient::with_oauth_rate_limit_retries`.
The client retries at most 8 times and honours up to 15 minutes of a server hint per
wait. It releases the lock while waiting. A retry that finds new credentials returns them.

These retries don't apply to automatic refreshes after HTTP 401 `token_expired` or to
`refresh_openai_oauth_token_if_expiring_for` calls before arko_agents requests. They
return a 429 immediately as the request's error for the agent's own rate-limit recovery.

### Several ChatGPT accounts

By default a client uses one account. Pass an ordered list to
`LLMClient::with_chatgpt_accounts(ChatGptAccounts)` to use several ChatGPT OAuth accounts
on the ChatGPT route. The first account has priority. When its plan runs out,
requests switch immediately to the next account and return as soon as the first is
usable again. They never move to the API key route.

```rust,no_run
use arko_ai::{ChatGptAccounts, CodexAuthFile, LLMClient};

# fn main() -> Result<(), arko_ai::Error> {
let main = CodexAuthFile::load("/home/me/.codex-200/auth.json")?;
let spare = CodexAuthFile::load("/home/me/.codex-100/auth.json")?;
let accounts = ChatGptAccounts::from_codex_auth_files([("pro-200", &main), ("pro-100", &spare)])?
    .with_observer(|event| println!("{event}"));
let client = LLMClient::new().with_chatgpt_accounts(accounts);
# Ok(()) }
```

Each account has its own client to refresh credentials and synchronize `auth.json`.
Use `ChatGptAccount::new(label, OpenAIClient)` or `ChatGptAccount::from_codex_auth_file`.
Choose a nonsecret label for events, logs, and usage reports. The list must have at
least one entry. It rejects duplicate labels, API keys, and multiple entries for the
same ChatGPT account.

#### When an account is set aside

The client sets an account aside only if the backend returns an error that would stop
a Codex turn:

- A plan usage limit (HTTP 429 `usage_limit_reached` with the reset time in `resets_at`).
- A credit, spending, or quota limit (`credit_balance_exhausted`, `usage_not_included`,
  `insufficient_quota`, and other `ErrorKind::Billing` codes).

Codex needs no setting or request parameter to use credits. It treats an account with
credits left as usable even after its usage windows are exhausted. Requests continue
on that account until the backend refuses it.

#### Drawing on credits

When response headers or a usage check show a window at 100% with credits left, the
list emits `ChatGptAccountEvent::UsingCredits` once. It won't emit it again until you
call `mark_usable` (for example after a reset) or a report shows no exhausted window
or no remaining credits. `ChatGptAccountStatus::drawing_credits` records this state.

Reports apply in arrival order. Usage headers arrive when the backend accepts a
request. A long response can finish after a usage check or a newer request, but its
older headers won't override those updates. The call still records its own headers in
`ModelCallUsage::plan_usage`.

`check_now()` also checks every account drawing on credits. `read_usage` counts as a
check. Headers without credit information preserve the last known credits, as in Codex.

#### Failover

If the backend refuses a request before generating output, the client resends it
unchanged to the next available account. This also applies to a streamed refusal before
any output. The list emits `ChatGptAccountEvent::Exhausted` and
`ChatGptAccountEvent::Switched`. It emits `Exhausted` once each time it sets an account
aside. Concurrent refusals on that account don't repeat the notification.

If a refusal arrives after output and another account is available, the stream fails
with a transient `Error::StreamTruncated`. The agent's retry goes to the other account.

When every account is set aside, the request fails with `usage_limit_reached`.
`retry_after` gives the earliest known reset. The agent pauses until then as it would
with a single account. Later requests fail immediately without being sent. The list
emits `ChatGptAccountEvent::AllExhausted` once. It can fire again only after an account
returns or is added and all accounts are exhausted again.

#### Coming back

The next request can try a previously exhausted account after its reset time or a
usage check. While a lower-priority account serves requests, the client checks the
accounts ahead of it at most once every 5 minutes (`with_status_check_interval`).
Checks run only during requests. To check all accounts set aside immediately, call
`ChatGptAccounts::check_now()`, for example after a manual reset.

Like Codex, the client sends `GET https://chatgpt.com/backend-api/wham/usage` with the
bearer token, `chatgpt-account-id`, and configured User-Agent. A manual reset appears
there immediately. The check allows another attempt if `rate_limit.allowed` is true or
credits remain, with no spend control or reached-limit type. A failed or inconclusive
check also allows another attempt.

- If the backend accepts the request, the account returns to service (`Usable`, then
  `Switched` with `SwitchReason::Restored`).
- Another refusal sets it aside again without a new event. This avoids repeated notices
  for limits the check misses, for example a per-model limit.
- Any other failure also moves the request to the next account. After a server error,
  short rate limit, connection timeout, or refresh timeout, the next request can try
  the account again. Other failures require another check. If no other account can
  serve the request, the client returns that failure as it would for one account,
  rather than a usage limit until another account resets.

Use `mark_usable(label)` to restore an account immediately without checking it.
`read_usage(label)` reads one account's usage without changing whether it's set aside.

`LLMClient::chatgpt_accounts()` returns the list shared by all clones. For each account,
`statuses()` reports:

- Whether it's active, when it was set aside and until when, and whether the next
  request will try it (`retry`).
- The last plan usage and credits reported in responses.
- The last usage check or `read_usage`, including remaining manual resets
  (`reset_credits_available`).

#### Conversation state across accounts

The `x-codex-turn-state` token belongs to the issuing account. Codex drops it on an
account change. Codex never switches accounts within a conversation, so it's unclear
whether one account accepts another's encrypted reasoning.

Each request sends only the serving account's reasoning items and turn-state token.
The conversation keeps everything. Items from a previous process belong to the first
account in the original list. Editing the list won't transfer them. The `prompt_cache_key`
stays the same but each account has its own cache.

#### Editing the list

Use `ChatGptAccounts::set_accounts` to add, remove, or reorder accounts while agents run.
Pass the complete list in preference order. It updates in place, so all clones including
the one in `LLMClient` use it from their next request. `accounts()` returns the current list.

An entry keeps its state if both its label and ChatGPT account match. This includes
availability, usage, credits, reasoning items, and turn-state tokens. New entries start
with a clean state. Their clients retain the supplied settings rather than inheriting
the `LLMClient`'s OpenAI settings. Omitted accounts leave the list. Requests already in
flight on a removed account finish without replaying their reasoning to another account.

#### Following a Codex file

```rust,no_run
# use arko_ai::{ChatGptAccounts, CodexAuthFile};
# fn main() -> Result<(), arko_ai::Error> {
let file = CodexAuthFile::load("/home/me/.codex/auth.json")?;
let accounts = ChatGptAccounts::from_codex_auth_files([("main", &file)])?.with_file_following();
# Ok(()) }
```

Use `with_file_following` to follow a Codex `auth.json` to another ChatGPT account,
for example after a new `codex login`. This applies to accounts loaded from a file or
associated with one through `ChatGptAccount::with_file`.

The client reads the file before sending a request to the account and again after an
authentication failure, for example a revoked token. It also reads files for accounts
set aside because signing in to another account can restore service after a plan runs out.

When the file identifies a new account, the entry switches to it and emits
`ChatGptAccountEvent::SignInChanged`. It keeps its label and position but starts with
clean state. The new account doesn't receive the previous account's reasoning or
turn-state token. After an authentication failure the client retries once per request
with the new login.

An unreadable file, a file without a ChatGPT login, or a login already in use by another
entry leaves the account and any error unchanged. The account's client adopts new tokens
for the same account even without file following.

#### Usage

`ModelCallUsage::account` names the account that served each call, and
`PlanUsage::credits` holds the credits each response reported (`x-codex-credits-*`).

#### The `LLMClient`'s OpenAI settings

The list keeps its clients as given, and clones of an `LLMClient` share it. The OpenAI
settings (originator, User-Agent, trace, request hook, idle timeout) of the clone that
sends a request apply to that request, whichever account it goes to, and to the token
refresh and usage checks it makes. Settings the clone leaves unset keep the account
client's own. `ChatGptAccounts::check_now`, `read_usage`, and `ChatGptAccount::client`
go with the clients as given. The OAuth methods (`refresh_openai_oauth_token_if_expiring`,
`openai_chatgpt_oauth_credentials`, `CodexAuthFile::sync`) act on the account the next
request would go to, and every account refreshes its own credentials before it is used.
`update_openai_auth` with ChatGPT credentials is refused, so update an account's own
client instead.

## Usage and cost

`UsageInfo` token counts mean the same thing for every provider:

- `input_tokens` is the total input, including cache reads (`cached_tokens`) and cache
  writes (`cache_write_tokens`). Anthropic reports uncached input separately, so arko_ai
  adds the cache counts back. For streams it uses the cumulative counts in the final
  `message_delta`. Anthropic usage records saved by earlier versions of arko_ai hold only
  the uncached input in `input_tokens`.
- `output_tokens` includes reasoning tokens. `reasoning_tokens` reports them separately
  when the provider does (OpenAI `output_tokens_details.reasoning_tokens`, Gemini thought
  tokens).
- `cache_write_1h_tokens` is the part of the cache writes made with the longer of the
  provider's two lifetimes, Anthropic's 1-hour TTL or OpenAI's 12-hour one (from
  `input_tokens_details.cache_write_tokens_details.ttl_12h_tokens`).

Cost estimates use the model registry's list prices for the resources actually used.

- The reported service tier takes precedence over the requested tier. OpenAI echoes
  `service_tier` (for example `default` after a Fast downgrade). Anthropic reports
  `speed: "fast"` and `service_tier`. ChatGPT OAuth uses the requested tier because the
  backend's response doesn't distinguish Fast calls.
- `GenerationConfig::with_openai_service_tier` requests Flex or Fast (`priority`) on
  supported OpenAI models. Only Fast is available over ChatGPT OAuth, as in Codex (see
  [ChatGPT OAuth requests](#openai-responses-replay-prompt-caching-and-chatgpt-oauth)).
  The estimate uses API Fast rates but the call isn't billed separately.
- `ModelPricing::service_tiers` stores prices per model. Tiers without published prices
  (Anthropic priority, OpenAI scale) use standard rates.
- `ModelPricing::cache_write_1h_cost_per_million` sets the rate for Anthropic 1-hour and
  OpenAI 12-hour writes. Claude charges 2x input and OpenAI GPT-5.6 and later charge 2.5x.
- `inference_geo: "us"` applies a 1.1x multiplier on Claude 4.6 and later. Tier and
  residency multipliers stack. `ModelPricing::schedule` switches prices on a given date,
  for example when a promotion ends.
- Token classes without separate prices use the input rate, including long-context rates.
  Examples include cached input on Pro models and cache writes on models without a
  separate write charge.

`total_cost` gives the estimate. Workflow budgets count `billed()`. The `billing` field
determines what the account pays:

| `BillingKind` | Billed amount |
| --- | --- |
| `Metered` | The estimate. |
| `Subscription` | Zero for ChatGPT OAuth. The estimate stays visible. |
| `NotCharged` | Zero for an Anthropic classifier refusal before any output in a category Anthropic doesn't bill. |
| `ProviderReported` | `reported_cost` plus any bring-your-own-key `upstream_cost`. Providers like [OpenRouter](#usage-and-cost-1) report the actual charge. |

`UsageInfo` implements `AddAssign` and `Sum`. Adding calls with different billing kinds
produces `BillingKind::Mixed` with the sum of the billed amounts.

`ModelCallUsage::subagent` identifies calls made for a model's own subagents (Claude
Code's `Agent` tool). It is `None` for the main conversation's calls. Use it to exclude
subagent calls when displaying conversation size or prompt cache usage.

### Request size by section

Providers report one total input count. Use `RequestSizes` to display bytes by section
for the system prompt, tool definitions, user text, assistant text, tool calls, and tool
results. It also reports images and their estimated tokens.

```rust
use arko_ai::RequestSizes;

let sizes = RequestSizes::of_request(&conversation, &config);
// Use bytes per token from an earlier request in this conversation, or about 3.
let tokens = RequestSizes::tokens(sizes.tool_results, 3.2);
let total = sizes.estimated_tokens(3.2);
```

`text_bytes()` sums the text sections before provider-specific framing. Use `add_message`
to update the sizes as the conversation grows. `Image::dimensions` reads PNG, JPEG, GIF,
and WebP dimensions from the header. `Model::image_tokens` estimates the image's token
count using the conversation model's rules:

| Provider | Tokens of an image |
| --- | --- |
| Anthropic | `⌈w/28⌉ × ⌈h/28⌉` after scaling to 2,576 px and 4,784 tokens (Claude 4.7 and later) or 1,568 px and 1,568 tokens |
| OpenAI | `⌈w/32⌉ × ⌈h/32⌉` times 1.2 after the model's own scaling, or 512 px tiles for older models |
| Google | 258, or 258 per tile of two thirds of the shorter side |

`Image::estimated_tokens` counts as for a current Claude model, and `add_message_for`
counts by a given model's rule.
arko_agents reports these sizes, with a bytes-per-token ratio calibrated from the
conversation's own requests, before each request (`AgentEvent::ModelRequestStarted`).

## Errors and retries

`Error::retry_class()` returns `Permanent`, `Transient`, `Capacity`, or `UsageLimit`.
Use `is_retryable()`, `is_capacity_error()`, and `is_usage_limit()` to check the class.
A plan limit like ChatGPT's `usage_limit_reached` is retryable only after it resets.
`retry_after()` gives the remaining time. `is_rate_limit()` identifies short rate limits
among transient errors (HTTP 429, `rate_limit_exceeded`, `slow_down`).

The client reads provider codes from `error.code`, `error.type`, `error.status`, and
OpenRouter's `error.metadata.error_type`. For stream errors after HTTP 200, numeric
HTTP-style codes and documented string codes stand in for the status. Examples include
Gemini Interactions `service_unavailable` and `deadline_exceeded` and Anthropic
`api_error` and `timeout_error`.

Permanent codes take precedence even on HTTP 429. These include authentication errors,
quota errors (`insufficient_quota`, `organization_usage_limit_exceeded`, or Gemini's
daily `quota_exceeded`), ChatGPT's `flex_unavailable`, invalid requests, context length
errors, and content policy violations. Other errors after HTTP 200 are `Transient`.
Limit the number of retries for these errors.

The client checks these sources for retry delays across providers:

- `Retry-After` and, on HTTP 429 only, `x-ratelimit-reset-*` for the exhausted limit.
- Body fields `retry_after_ms`, `retry_after`, `resets_at`, and OpenRouter's
  `error.metadata.headers.X-RateLimit-Reset`.
- For rate limits without those hints, a delay in the message ("Please try again in
  2.5s"), parsed as in Codex.

All hints are capped at `retry::MAX_SERVER_DELAY_HINT` (30 days) so they can safely be
added to the current time.

A provider error displays the failure, code, HTTP status, and provider message once.
For example, "OpenAI refused the request (cyber_policy): This content was flagged for
possible cybersecurity risk. ...". `ProviderError::message` keeps the full body for
logs and classification.

arko_ai doesn't retry model calls itself. arko_agents and OAuth refresh retries use
`arko_ai::retry::BackoffPolicy` for capped exponential backoff with equal jitter.
A server hint sets the minimum delay and jitter adds to it.

### Error kinds

The retry class tells you whether retrying might help. `Error::kind()` returns an
`ErrorKind` so you can assess the impact on other work without parsing error messages.
It doesn't change the retry class.

| `ErrorKind` | Means | Examples |
|---|---|---|
| `Authentication` | The credential is missing, invalid, expired, or revoked. Every request that uses it fails until it is renewed. | HTTP 401. `invalid_api_key`, `authentication_error`, `token_expired`, `invalid_grant`. Gemini's 400 "API key not valid". Arko's `AuthenticationFailed` and `MissingApiKey`. |
| `Permission` | The credential works but may not use this model, feature, or region. | HTTP 403. `permission_error`, `PERMISSION_DENIED`, `unsupported_country_region_territory`. |
| `Billing` | The account reached a credit, spending, or quota limit. | HTTP 402. `insufficient_quota`, `billing_error`, `payment_required`, Gemini's `quota_exceeded`, ChatGPT spending limits. |
| `ContextOverflow` | The request's input is over the model's input limit. | `context_length_exceeded`. "prompt is too long: N tokens > M maximum" (Anthropic). "Your input exceeds the context window of this model" (OpenAI, ChatGPT backend). "maximum context length is N tokens" (OpenAI Chat, OpenRouter). "The input token count (N) exceeds the maximum number of tokens allowed (M)" (Gemini). |
| `RequestTooLarge` | The body, or one value in it, is over a size limit. | HTTP 413. `request_too_large`, `string_above_max_length`. |
| `InvalidRequest` | Any other request the provider rejects, or arko doesn't send. | HTTP 400 or 422 without a more specific code or phrase. Image and parameter codes. `DaybreakUnavailable`. |
| `NotFound` | The model or resource doesn't exist or isn't available. | HTTP 404. `model_not_found`, `not_found_error`. |
| `Refusal` | The model or a filter around it declined the content. | `Error::Refusal`, `content_policy_violation`. |
| `CyberPolicy` | OpenAI declined the request with its `cyber_policy` code. | `cyber_policy`. |
| `Unsupported` | A feature the provider or arko doesn't support. | HTTP 501. `UnsupportedFeature`, `ModelNotSupported`. |
| `Unknown` | Not classified. | Rate limits, capacity errors, server failures, network failures, and unrecognized errors. |

The client checks for a specific error code first, then an HTTP status (401, 402, 403,
404, 413, 501), then documented phrases in a rejected request's message. For example,
a generic `invalid_request_error` or `INVALID_ARGUMENT` with an overlong prompt maps to
`ContextOverflow`. If the provider changes the wording, the error stays `InvalidRequest`
or `Unknown` rather than being misclassified.

`ErrorKind::from_claude_code` classifies a failed CLI turn using its `error` field
(`authentication_failed`, `billing_error`, `invalid_request`, ...), `api_error_status`,
`terminal_reason` (`prompt_too_long`), and text. Kinds serialize in snake_case (`as_str`).
Kinds added by later versions load as `Unknown`.

arko_agents records the kind on pauses, failures, and error events. arko_workflows
records it in `AgentResult::failure_kind`.

## Long requests

The shared HTTP client for models has no overall request deadline. Connection setup
has a 30-second limit and idle pool connections have a separate limit. Drop a request's
future to cancel it. The client returns 3xx responses as errors instead of following
redirects so credentials don't reach another host.

By default a response can take as long as the connection stays open. Models can reason
silently for a long time, sometimes over an hour for GPT Pro. A stream may send nothing
until reasoning finishes. A short timeout can interrupt a healthy response. Retrying
then repeats the work and can incur another charge.

Use `LLMClient::with_stream_idle_timeout(duration)` to set an idle timeout for every
provider. If a stream receives no data (events, keep-alive comments, or pings) for
`duration`, it ends with a transient `Error::StreamTruncated`. Existing retry logic
applies. Set the timeout well above the longest expected silent interval, for example
`Duration::from_secs(2 * 60 * 60)`.

Only gaps after the response body starts count. The timeout doesn't cover the wait for
status and headers or nonstreaming responses. `generate_text` doesn't stream except over
ChatGPT OAuth. The setting stays local. To set it on `OpenAIClient`, `AnthropicClient`,
`GoogleClient`, or `OpenRouterClient`, use `with_stream_idle_timeout(Some(duration))`.

## Voyage embeddings

Use `EmbeddingClient` to embed text with Voyage. Pass a key with `with_voyage_api_key`
or use `from_env` to read `VOYAGE_API_KEY`:

```rust
use arko_ai::{EmbeddingClient, EmbeddingConfig, EmbeddingProviderIdentifier, VoyageInputType};

let client = EmbeddingClient::from_env();
let config = EmbeddingConfig::new(EmbeddingProviderIdentifier::Voyage, "voyage-code-4")
    .with_voyage_input_type(VoyageInputType::Document)
    .with_output_dimensionality(1024);
let response = client.embed(vec!["fn main() {}".into()], &config).await?;
```

The current text embedding models support 32,000 tokens per input, up to 1,000 inputs per
request, and 256, 512, 1024 (default), or 2048 output dimensions:

| Model ID | Total tokens per request | Standard USD per million tokens |
| --- | ---: | ---: |
| `voyage-4-large` | 120,000 | $0.12 |
| `voyage-4` | 320,000 | $0.06 |
| `voyage-4-lite` | 1,000,000 | $0.02 |
| `voyage-code-4` | Not published (320,000 observed) | $0.12 |

The client also accepts `voyage-3.5`, `voyage-3.5-lite`, `voyage-3-large`, and
`voyage-code-3`. Estimates use standard endpoint rates before credits or discounts.
Use `VoyageInputType::Query` for search queries.

The client checks limits before sending. For `voyage-code-4`, `max_batch_total_tokens`
is `None` so Voyage checks the aggregate limit. The client still checks the per-input
and item-count limits. Voyage reports a 320,000-token limit and `error_code`
`TOO_MANY_TOKENS_IN_BATCH` (`ErrorKind::ContextOverflow`) for oversized batches.

Split long inputs first. arko_ai sends `truncation: false` unless you request Voyage
truncation with `with_voyage_truncation(true)`. Either way, an input over the per-input
limit fails locally with `Error::TokenLimitExceeded` before Voyage can truncate it.
Responses are reordered by the provider's item indexes.

#### Tokenizer

A blocking worker counts tokens with the matching Hugging Face `voyageai/<model_id>`
tokenizer. Truncation and padding are disabled. The cache is keyed by repository and
revision. Concurrent first loads share one initialization. Use `with_tokenizer_revision`
to pin a revision and `with_hf_token` for gated tokenizers. The token isn't serialized,
so set it again after loading the configuration.

The first load downloads the tokenizer from the Hugging Face Hub (huggingface.co) to
`HF_HOME` (default `~/.cache/huggingface`). Later loads use the cache without a network
request, even across runs. If the Hub is unreachable, set `HF_ENDPOINT` to a mirror or
copy the cache from a machine with the tokenizer.

A failed download returns `Error::TokenizerError` with these settings. For a missing
repository or revision (404), the error identifies the repository and revision instead
of suggesting a mirror. Other failures, including a damaged cache file, are reported
as received. Loading also fails if neither a home directory nor `HF_HOME` is
available. No request goes to Voyage on failure.

#### Voyage errors

Voyage doesn't document which failed requests are free, so arko_ai leaves retries to
the caller. Use `Error::retry_class()` to decide whether to retry. `Error::ProviderError`
keeps the HTTP status, the body in its message (`{"detail": ...}` for 4xx), and any
`Retry-After` delay. Classification follows Voyage's
[error codes](https://docs.voyageai.com/docs/error-codes):

| HTTP status | Classification |
| --- | --- |
| 400 | Permanent. `InvalidRequest` by default, `ContextOverflow` for an input over the context window or a batch over the total token limit, `RequestTooLarge` for too many inputs. |
| 401, 403 | Permanent (`Authentication` and `Permission` respectively). |
| 429 | Transient rate limit. |
| 500 | Transient server error. |
| 502, 503, 504 | `Capacity` with code `service_unavailable` ("Service Unavailable", "high traffic"). |

Losing the connection before any response returns a transient `Error::HttpError` without
a status. It's unknown whether Voyage processed the request.

A truncated HTTP 200 returns `Error::HttpError`. A malformed HTTP 200 response returns
`Error::JsonError`. This covers parse errors and missing, duplicate, wrong-dimension,
non-finite, or zero vectors. Both errors are permanent with kind `Unknown` because Voyage
answered and may have billed the request.

Voyage documents these limits and errors in its
[model guide](https://docs.voyageai.com/docs/embeddings),
[API reference](https://docs.voyageai.com/reference/embeddings-api),
[error codes](https://docs.voyageai.com/docs/error-codes),
[pricing](https://docs.voyageai.com/docs/pricing), and
[tokenizer documentation](https://docs.voyageai.com/docs/tokenization).

## OpenRouter

`Provider::OpenRouter` talks to OpenRouter's native Chat Completions API
(`POST https://openrouter.ai/api/v1/chat/completions`) with its routing, caching, and
reasoning extensions. It does not use OpenRouter's Responses or Anthropic Messages
compatibility APIs.

```rust
use arko_ai::{GenerationConfig, LLMClient, Model, ReasoningConfig, ReasoningEffort};

let client = LLMClient::from_env()?; // reads OPENROUTER_API_KEY among others
let mut conversation = client.new_conversation(Model::openrouter("anthropic/claude-opus-5.5"));
conversation.add_user_message("Hello");
let config = GenerationConfig::default()
    .with_max_tokens(4096)
    .with_reasoning(ReasoningConfig::openrouter_effort(ReasoningEffort::High));
let response = client.generate_text(&conversation, config).await?;
```

To configure OpenRouter explicitly, use `LLMClient::with_openrouter_api_key` or
`with_openrouter_client(OpenRouterClient::new(key)...)`. Use `OpenRouterClient::with_base_url`
for a regional hostname, proxy, or test server.

To use both `https://us.openrouter.ai/api/v1` and `https://eu.openrouter.ai/api/v1`,
choose a base URL per chat request with `with_base_url_for(|slug| ...)`. Returning
`None` uses the client's base URL.

### Models and the catalog

`Model::openrouter(slug)` accepts any slug without a network request. Examples include
`anthropic/claude-opus-5.5`, `openrouter/auto`, `~anthropic/claude-sonnet-latest`,
`openai/gpt-6-luna:floor`, and `@preset/name`. Without a catalog, requests skip validation.
Unknown limits and prices are 0. Costs come from OpenRouter's reported `usage.cost`.

OpenRouter models aren't in the static registry, so `Model::list` returns an empty list
for this provider. Saved agent configurations keep a model snapshot. A hand-written
`provider: OpenRouter` configuration loads a model without metadata.

The client fetches the catalog only on request. Clones share the in-memory copy.

- `OpenRouterClient::fetch_models()` calls the public `GET /models` without a key.
- `fetch_user_models()` calls `GET /models/user`. The key's provider preferences,
  privacy settings (including ZDR), and guardrails filter the results.
- `OpenRouterCatalog::from_json` loads a saved response.

`OpenRouterClient::model(slug)` then returns a `Model` with context length, the top
provider's output limit, image input, and prices. Variant suffixes resolve to the base
model. Prices include cache reads, writes, and 1-hour writes. For long-context pricing,
the client uses the first `pricing.overrides` entry with only a `min_prompt_tokens`
condition. It skips time windows and unknown conditions.

`Model::openrouter_info()` gives supported parameters, input and output modalities,
supported and default efforts, and whether reasoning is mandatory.

With a catalog loaded or a model from the catalog, validation rejects the following
before sending:

- Unknown slugs except `@preset/…`. For `model@preset/…` it checks the model.
- Unlisted parameters (`temperature`, `reasoning`, `tools`, `tool_choice`, `verbosity`,
  `max_tokens`) that OpenRouter would otherwise silently drop.
- Images for text-only models.
- `effort: none` or `enabled: false` if reasoning is mandatory.

### What is sent

The client omits optional fields unless needed so OpenRouter and the serving provider
can apply their defaults. It sends no attribution or metadata headers by default.

| Field | Sent when | Otherwise |
| --- | --- | --- |
| `model`, `messages` | always (the system message first) | |
| `session_id` | always, as `Conversation::prompt_cache_key` (at most 256 characters) | sticky routing keyed on the opening messages |
| `prompt_cache_key` | prompt caching is enabled | |
| `cache_control` (top level, `ttl` from `anthropic_cache_ttl`) | caching is enabled and the model is `anthropic/…` (Claude is cached only on request) | |
| `prompt_cache_options: {mode: "explicit"}` | Caching is disabled on an OpenAI model that bills cache writes (GPT-5.6 and later). The client checks the catalog or, without one, the registry model with the same ID. | automatic caching |
| `max_tokens` | `GenerationConfig::max_tokens` is set | provider default (sending it also limits routing to endpoints that allow it) |
| `temperature` | set explicitly | provider default |
| `reasoning` | `ReasoningConfig::OpenRouter` is set | the model's default (`reasoning.default_enabled` / `default_effort` in the catalog) |
| `verbosity` | set. Rejected together with `reasoning.effort` on Claude, where OpenRouter maps verbosity to `output_config.effort` | `medium` |
| `tools`, `tool_choice`, `parallel_tool_calls` | from `ToolConfig` (`strict` is passed through) | |
| assistant `tool_calls[].function.arguments` | Always. Invalid JSON is replayed verbatim to `openai/` models. Other models require an object, so they get `{}` and the tool result explains the error. | |
| `provider` | preferences are configured, or the Auto Exacto policy applies | price-weighted load balancing |
| `models` | fallback models are configured | no model fallback |
| `plugins` | Auto Router settings with `openrouter/auto` (`auto-router`) or `openrouter/auto-beta` (`auto-beta-router`) | |
| `user`, `service_tier` | configured | account-level identity, default tier |
| `usage`, `stream_options`, `transforms` | never (deprecated no-ops). Usage is always returned | |

Requests include `Authorization: Bearer …`. For a `strict` Claude tool the client sends
`x-anthropic-beta: structured-outputs-2025-11-13` so OpenRouter doesn't strip `strict`.
On Claude, `interleaved_thinking: Some(true)` adds `interleaved-thinking-2025-05-14`.

### Options

Set defaults with `OpenRouterClient::with_default_options` and override them per request
with `GenerationConfig::with_openrouter_options`. The client merges `OpenRouterOptions`
field by field. Request values take precedence even inside `provider` and `auto_router`.
All options serialize with saved agent configurations.

`provider` (`ProviderPreferences`) accepts every documented field:

- `order`, `only`, `ignore`, `allow_fallbacks`, and `require_parameters`.
- `data_collection`, `zdr`, `enforce_distillable_text`, and `quantizations`.
- `sort` (a strategy or `{by, partition}`), `max_price`, `preferred_min_throughput`,
  `preferred_max_latency`, and per-provider `options`.

`ProviderPreferences::pinned("anthropic")` sends `only` and `allow_fallbacks: false`.
Using `order` would disable sticky routing and the associated prompt cache.
`ProviderPreferences::zdr_only()` restricts routing to Zero Data Retention endpoints.
Claude then runs only on Bedrock or Vertex and OpenAI models mostly on Azure.

`fallback_models` (`models`) is off by default. When enabled, OpenRouter tries the next
model on any error, including moderation and refusal errors before output. Another
model may therefore answer a refused prompt.

`auto_router` (`AutoRouterOptions`) sets `allowed_models`, `excluded_models`, `cost_tier`,
and `provider` overrides. You can set it once on the client because it applies only to
`openrouter/auto` and `openrouter/auto-beta`. `AutoRouterOptions::zdr()` restricts router
requests to ZDR endpoints and denies data collection. OpenRouter doesn't document how
fully the router's task classifier honours ZDR. For a hard guarantee, use a dedicated
API key with an OpenRouter ZDR guardrail.

Auto Exacto reorders providers by tool-calling quality on every request with tools.
This overrides sticky routing and can cause prompt cache misses in agent loops. Set
`auto_exacto` to an `AutoExactoPolicy`:

- `CacheAware` (default) sends `provider.sort: "price"` to disable Auto Exacto on tool
  requests with caching enabled if the model bills cache writes. It checks for a
  positive `input_cache_write` in the catalog or, without a catalog, an `anthropic/` or
  `openai/` slug. Otherwise it leaves routing unchanged.
- `AllowAutoExacto` never adds a sort.
- `DisableAutoExacto` always adds one on tool requests.

An explicit `sort` or `order` or a sorting variant (`:exacto`, `:nitro`, `:floor`) always
takes precedence.

You can also set `service_tier` and `user` (a per-user identifier for abuse isolation).
For app attribution, use `OpenRouterClient::with_app_attribution(AppAttribution::new(url)...)`.
Only this option sends `HTTP-Referer`, `X-OpenRouter-Title`, `X-OpenRouter-Categories`,
and `X-OpenRouter-App-Visibility`.

### Reasoning

OpenRouter models accept only `ReasoningConfig::OpenRouter(OpenRouterReasoning)`.
Set `effort` (`none` to `max`) or `max_tokens`, not both. OpenRouter clamps the effort
to the nearest supported level. Other fields are `exclude`, `enabled`, `summary`,
`context`, and `mode`.

The client drops other variants with a warning. To convert OpenAI effort and summaries,
Anthropic budgets or adaptive effort, or Gemini budgets and levels explicitly, call
`ReasoningConfig::to_openrouter()`. It fails if there's no equivalent.

For Claude, the client checks that reasoning `max_tokens` is below the request's
`max_tokens` before sending. `exclude: true` hides reasoning text but doesn't prevent
billing. Avoid it in tool loops. OpenRouter doesn't document whether it also hides the
`reasoning_details` needed to continue tool calls.

The client preserves `message.reasoning_details` in `ReasoningArtifact::OpenRouter { details }`.
It replays each assistant turn's details verbatim and in order so Claude signatures
and Gemini thought signatures still match on subsequent calls. It drops artifacts from
other providers and logs this at debug level.

The client merges streamed detail chunks by `index`. It concatenates `text`, `summary`,
and `data` and takes other non-null fields like `signature`. `StreamEvent::ReasoningChunk`
contains `delta.reasoning` or the text of `reasoning.text` and `reasoning.summary` items.
Encrypted items stay hidden. The client never inserts a streamed `[REDACTED]` placeholder
into encrypted data from other chunks.

`Model::supports_forced_tool_choice` applies Anthropic's rules to `anthropic/` slugs and
catalog alias targets. Forced choices aren't available on Claude Fable and Mythos 5.1
and 5.2, Opus 5.5, Sonnet 5.5, or with a manual thinking budget. On Claude models without
adaptive thinking, OpenRouter reasoning implies a manual budget. A reasoning `max_tokens`
setting also implies one on models that accept budgets.

### Mid-conversation effort updates

Call `Conversation::add_reasoning_effort_update(ReasoningEffort::Low)` just before the
user turn where the new effort should take effect. Keep the update in history. Earlier
turns stay unchanged so their prompt cache remains valid.

OpenRouter receives a system message with `configuration_update` and no content (Chat
Completions format). A second update before another message replaces the pending one
because OpenRouter rejects adjacent updates. The client rejects updates between tool
calls and their results before sending. You can't combine updates with pro reasoning
or OpenAI `-pro` models.

OpenRouter lists Claude Fable 5.1 and OpenAI GPT-6 Astra as the first models with support.
Claude Opus 5 also accepts updates. OpenRouter enables other models as providers add
support and returns HTTP 400 for unsupported models. Claude rejects `none`, so arko
rejects it before sending for `anthropic/` models. It sends `minimal` as `low`. Other
providers reject conversations containing updates with `Error::UnsupportedFeature`.

### Responses and streams

| `finish_reason` | `StopReason` |
| --- | --- |
| `stop` | `EndTurn` (`ToolUse` with tool calls, `StopSequence` for a native `stop_sequence`) |
| `tool_calls` | `ToolUse` |
| `length` | `MaxTokens`. The first tool call whose arguments were cut off is dropped with every call after it |
| `content_filter` | `Refusal`, with `SafetyClassifier` when `native_finish_reason` is `refusal` (Anthropic's classifier), `Model` when `message.refusal` is set, and otherwise `ContentFilter` |
| `error` | an error (see below) |
| anything else | `Other` with the raw value |

With any other finish reason, `message.refusal` indicates a `Model` refusal. Refusal
text doesn't appear in the message text or `TextChunk` events. `ModelCallUsage::stop_reason`
keeps the raw `finish_reason` and `stop_details` includes `native_finish_reason`.

`ModelCallUsage::model` identifies the serving model by its dated permaslug. If the
model differs from the requested one (fallbacks, routers, `~…-latest` aliases), the
client sets `requested_model`. `upstream_provider` records OpenRouter's `provider` field
when present.

Permaslugs can change the word order, for example `anthropic/claude-4.5-sonnet-20250929`
for `anthropic/claude-sonnet-4.5`. With catalog metadata the client compares the serving
model to the canonical slug. Otherwise only recognizable changes count (routers, `~`
aliases and presets, configured fallbacks, or a different vendor). Variant suffixes
and trailing dates never count.

Streams skip `: OPENROUTER PROCESSING` keep-alives and assemble calls by `index`. A new
ID at an existing index starts another call. `ToolCallStart` and `ToolCallArgumentsDelta`
use the zero-based position in the final `message.tool_calls` list rather than the raw
OpenRouter index. Calls appear in order of first occurrence.

A token limit preserves only calls before the first truncated one, so each retained
call keeps its announced position. A discarded call may already have emitted
`ToolCallStart`. The last usage chunk repeats the finish reason for accounting. It
doesn't end the stream a second time. After a finish reason, `End` arrives with `[DONE]`
or the usage chunk. An earlier stop yields `Error::StreamTruncated`.

### Usage and cost

`input_tokens` comes from `prompt_tokens` and includes cache reads and writes.
`output_tokens` comes from `completion_tokens` and includes reasoning. The token details
supply `cached_tokens`, `cache_write_tokens`, and `reasoning_tokens`.

`usage.cost` gives the charge (`BillingKind::ProviderReported`). With bring-your-own-key
routing it covers only OpenRouter's fee. `UsageInfo::upstream_cost` records the provider's
charge from `cost_details.upstream_inference_cost`. Both are billed. The client estimates
cost from prices only when the response omits the cost.

### Errors

The client classifies errors by `error.metadata.error_type` first, then HTTP status.
For errors after HTTP 200, numeric `error.code` replaces the status. This applies to
stream chunks, responses with `error` instead of choices, and `choices[0].error`.

- A provider `refusal` error becomes `Error::Refusal` with `SafetyClassifier`. Examples
  include GPT-6 `bio_policy` and `cyber_policy` blocks. `content_policy_violation` and
  moderation flags (`metadata.reasons`, `flagged_input`) give `ContentFilter`. Neither
  kind of refusal is retried.
- 402 is retryable only for the in-flight spending budget
  (`limit_source: openrouter_in_flight_budget`) with a `Retry-After`. Exhausted credits or
  key limits are permanent.
- "No available model provider meets your routing requirements" and "No allowed
  providers" (503, sometimes 404) are a permanent configuration error
  (`code: no_eligible_provider`), unless a 503 carries a retry hint (`Retry-After` or a
  delay in the body). OpenRouter sends `Retry-After` "when every attempted provider
  returned a retry hint", so the error is then transient and keeps the delay.
- Rate limits, `provider_overloaded` (capacity), `provider_unavailable`, `timeout`, and
  `server` are retryable. `Retry-After` is kept.

### Other generation settings

The client drops `openai_reasoning_mode`, `anthropic_thinking_enabled`,
`openai_service_tier`, `anthropic_fast_mode`, and `anthropic_inference_geo` with one
warning per setting. It sends no OpenRouter equivalent for them. Use `OpenRouterReasoning`
and `OpenRouterOptions` instead.

On Claude models the client handles four more settings:

- It sends `anthropic_cache_ttl` and `interleaved_thinking: Some(true)` (see
  [What is sent](#what-is-sent)). `interleaved_thinking: Some(false)` is an error
  because OpenRouter can't disable it.
- It accepts `anthropic_summarized_thinking` and `long_context` without changing the
  request. OpenRouter already returns summarized thinking and enables extended context
  where available.

On other models the client drops all four settings with a warning.

### Known gaps

- Chat Completions lacks Responses and Messages features, including Anthropic's
  `stop_details` category and explanation and OpenAI's `phase` for GPT-5.x. Without
  `phase`, multi-turn quality can suffer on GPT-5.3-codex through GPT-5.5. Use the
  OpenAI provider for those models. OpenRouter also strips OpenAI async tools on this API.
- Server tools, `response_format`, stop sequences, logprobs, `n > 1`, the debug echo, and
  `GET /generation` statistics aren't exposed.
- `provider.max_price` uses JSON numbers per OpenRouter's routing guide. The OpenAPI
  schema specifies strings.
- Plain `message.reasoning` without `reasoning_details` streams but isn't stored or
  replayed on later turns.
- The client passes `parallel_tool_calls` through (`Model::supports_disabling_parallel_tool_calls`
  is true) although the catalog lists it for few models. The live suite checks that it
  reaches Claude, GPT, and Gemini.
- OpenRouter doesn't document the `error_type` for the "routing requirements" 503. If
  OpenRouter marks it as an outage, it stays retryable.
- The opt-in live suite also covers undocumented behaviour around `reasoning_details`
  round trips and tool continuation, cache hits with `session_id`, the Auto Router with
  ZDR, and effort updates:

  ```bash
  OPENROUTER_API_KEY=... cargo test -p arko_ai openrouter::live_tests -- --ignored --nocapture --test-threads=1
  ```

## Claude Code

`arko_ai::claude_code` drives the installed Claude Code CLI over the stream-json control
protocol used by Anthropic's Python and TypeScript Agent SDKs. The module implements
the protocol directly without Node or Python.

`Provider::ClaudeCode` models run Claude Code's own agent loop. `LLMClient` rejects
requests to them with `Error::ModelNotSupported`. arko_agents runs them in Claude Code
sessions (see [Claude Code models](arko_agents-guide.md#claude-code-models)).

The CLI runs unmodified, under whatever login the user already has (or an API key in its
environment). This module never reads, stores, or refreshes credentials and makes no
requests of its own. Claude Code makes the model calls. Plan limits assume ordinary,
individual use, so shared or production automation should run Claude Code with an API
key.

```rust,ignore
use std::sync::Arc;
use arko_ai::claude_code::*;

let mut session = ClaudeSession::start(ClaudeOptions {
    model: Some("claude-opus-5-5".into()),
    effort: Some(Effort::High),
    permission_handler: Some(Arc::new(my_approvals)),
    tool_servers: vec![Arc::new(ToolServer::new("arko").tool(Arc::new(my_tool)))],
    setting_sources: Some(Vec::new()),
    ..ClaudeOptions::default()
})
.await?;
session.send("Summarize the open TODOs in this repository.").await?;
let turn = session.receive_turn().await?;
println!("{:?}", turn.result.result);
let id = session.session_id();
session.close().await?;
```

| Capability | How |
| --- | --- |
| Turns | Each conversation has one process. `send` starts a turn and `receive_turn` collects it through its `Result`. Messages sent mid-turn reach the model at the next tool boundary without splitting the turn. The CLI puts them in a system message after the tool result. `send_human` marks text with `origin` set to `human` so it follows the tool result as a text block in the same user message. |
| Delivery | `command_lifecycle` messages (`Message::Other`) track each sent message by UUID. `started` means the CLI accepted it into the conversation just before the next model request. `completed` means the turn ended. `cancelled` means the message didn't reach a turn or the turn stopped. A message cancelled after `started` stays in the conversation. |
| Model and effort | Set `--model` and `--effort` per process. Use `set_model` to switch models mid-session. To change effort, start a new session with `SessionStart::Resume`. |
| System prompt | `system_prompt` sets `--system-prompt` or `--append-system-prompt`. Claude Code saves the prompt at the first request and reuses it for later requests and resumes until compaction. To change the prompt on resume, set `system_prompt_snapshot: Some(false)` (`--system-prompt-snapshot off`) on that launch and every later one. The CLI then uses the prompt supplied at launch. |
| Conversation history | Claude Code saves the transcript. Keep `session_id()` and use `SessionStart::Resume { session, fork, at }`. To resume at an earlier message, pass its `uuid` or the UUID from `send` as `at`. `SessionStart::WithId` names a new session. `SessionStart::Fork { session, at, new_session }` copies the original through `at` into `new_session` without changing the original. |
| Approvals | `permission_handler` answers the CLI's `can_use_tool` requests (`--permission-prompt-tool stdio`) |
| Hooks | `hooks` registers host callbacks for events such as `PreToolUse`. `Hook::deny_tool` blocks a call |
| Host tools | `tool_servers` exposes in-process MCP servers over the same pipes. The model sees `mcp__<server>__<tool>`. When `ClaudeTool::read_only` returns `true`, the tool gets `readOnlyHint` and Claude Code runs those calls in the same response concurrently. |
| Settings | Pass `settings` (`--settings`), for example `{"autoCompactEnabled": false}` or `{"promptCacheTtl": "1h"}`. By default Claude Code caches the main conversation for 1 hour on a subscription within its limits or 5 minutes with an API key. `usage.cache_creation` reports the split per request. `setting_sources` (`--setting-sources`) selects the user's settings files. `Some(vec![])` loads none. |
| Control | `interrupt`, `set_model`, `set_permission_mode`, and `request_usage`. The last requests plan usage data and returns the response channel. |
| Messages | `Message` variants keep raw JSON so you can still access unmodelled message types. |
| Usage | Add Anthropic's separate `input_tokens`, `cache_read_input_tokens`, and `cache_creation_input_tokens` counts for total input. An `assistant` message reports the output count at stream start. One response may span messages with the same ID. The turn's `result` sums all its requests. With `include_partial_messages`, the `message_delta` stream event gives final usage per request. |

On Windows the npm launcher `claude.cmd` needs a shell. The client runs
`bin/claude.exe` directly or uses `node` with `cli.js` for older releases. It uses native
installations as found.

A program running inside Claude Code inherits the session ID (`CLAUDE_CODE_SESSION_ID`),
messaging socket, and effort. The client removes those variables so the new CLI runs in
its own session. Unless overridden in `ClaudeOptions::env`, it also:

- Removes `CLAUDE_AUTO_BACKGROUND_TASKS` (runs subagents in the background),
  `CLAUDE_CODE_BG_TASKS_REPORT_RUNNING`, `CLAUDE_AUTOCOMPACT_PCT_OVERRIDE`,
  `CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD`, and `CLAUDE_CODE_USER_EMAIL`.
- Sets `CLAUDE_BASH_MAINTAIN_PROJECT_WORKING_DIR=1` so every `Bash` call starts in the
  session directory used by the host to check commands. Otherwise the CLI preserves a
  `cd` across calls.
- Sets `DISABLE_AUTOUPDATER=1` (`NO_SELF_UPDATE`). An automatic update would replace the
  binary while sessions are running. The user's own preference isn't read when settings
  files are excluded.

The CLI and its descendants run in a separate process group (on Windows, a job object
that kills its processes when closed). Calling `close` or dropping the session kills
both the CLI and any command left running by Bash.

Use `process_tree::ProcessTree` for the same behaviour with other commands.
`ProcessTree::spawn(&mut command)` returns the child and a tree. Calling `kill` or dropping
the tree stops both. Kill the tree before collecting the child's exit status, as
`ProcessTree::wait(&mut child)` does. On Unix the group ID is the child's process ID.
Another program can reuse it after the child is collected. `process_tree::exited(&mut child)`
waits for the child to exit without collecting it.

## Examples and tests

The `llm_client_cli` example sends one prompt or runs an interactive chat with any
configured provider, reading credentials with `LLMClient::from_env()` (and a `.env`
file). `--codex-auth` takes the OpenAI credentials from the Codex `auth.json` instead
(`--codex-auth-json PATH` from another file), through `with_codex_auth_file`. The
`OPENAI_OAUTH_*` variables are then not read:

```bash
cargo run -p arko_ai --example llm_client_cli -- --help
cargo run -p arko_ai --example llm_client_cli -- text -m claude-opus-5-5 -p "Hello"
cargo run -p arko_ai --example llm_client_cli -- text -m gpt-6-astra -p "Hello" --codex-auth
cargo run -p arko_ai --example llm_client_cli -- chat -m anthropic/claude-opus-5.5 --reasoning-level high
```

The `chatgpt_accounts_check` example checks [several ChatGPT accounts](#several-chatgpt-accounts)
live. It reads each account's usage, and optionally sends one short request through the
list (`--request`) or hands one account's encrypted reasoning to the other
(`--portability`):

```bash
cargo run -p arko_ai --example chatgpt_accounts_check -- \
    --auth ~/.codex-200/auth.json --auth ~/.codex-100/auth.json --request --portability
```

`--reasoning` sends no effort or level. OpenAI uses the default effort without
reasoning summaries. GPT-5.1, 5.2, and 5.4 don't reason by default. Pass
`--reasoning-level` to request an effort and summaries. Claude
models that need a manual thinking budget get half of `--max-tokens` (or of the model's
output limit), between 1,024 and 16,000 tokens. `--reasoning-level` and
`--reasoning-effort` set the effort, level, or budget explicitly.

`claude_code_live` runs a short conversation against the installed Claude Code CLI (a
tool call, a hook, a second turn, and a resume), and `claude_code_delivery_probe`
measures when a message sent mid-turn reaches the model. Both use the CLI's login and
count against its usage. `RUST_LOG=arko_ai::claude_code::wire=trace` logs the raw
stream-json traffic of any Claude Code session, one line per message (`->` to the CLI,
`<-` from it). `claude_code::WIRE_LOG` names the target.

`embeddings_demo` requests Voyage embeddings with `VOYAGE_API_KEY`, and
`oauth_cache_probe` measures prompt-cache hits on the ChatGPT OAuth path with the
credentials in a Codex `auth.json`. With `--idle-gap` it measures how long an idle
conversation's cache lasts.

The unit tests use local fixtures and make no provider calls. The Claude Code tests run
a fake CLI (`tests/fixtures/fake_claude.py`) and need Python 3 (`ARKO_TEST_PYTHON`
selects the interpreter):

```bash
cargo test -p arko_ai --lib
```

Tests that need the network (a Hugging Face tokenizer download, live OpenRouter
requests) are marked `#[ignore]`. See [Known gaps](#known-gaps) for the OpenRouter suite.
