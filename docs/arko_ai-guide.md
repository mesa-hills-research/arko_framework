# arko_ai guide

This guide covers arko_ai in depth, with clients for OpenAI (API key or ChatGPT OAuth),
Anthropic, Google Gemini, [OpenRouter](#openrouter), Claude models run through an installed
[Claude Code](#claude-code) CLI, and Voyage text embeddings. The
[README](../arko_ai/README.md) shows how to add the crate and gives a first example, and the
[reference map](reference-map.md#arko_ai) lists every setting's default.

## Generating text

One `LLMClient` sends a `Conversation` to the provider of its model. `generate_text` returns a `GenerationResponse` with the assistant `message`, its
`usage` and `model_call_usage`, a normalized `stop_reason`, and any `refusal`.
`generate_stream` yields `TextChunk` and `ReasoningChunk` events, `ToolCallStart` and
`ToolCallArgumentsDelta` for native tool calls, `Refusal`, and finally `End` with the
complete response. Add each response to the conversation with
`add_assistant_message_from_response`, which keeps the provider's reasoning artifacts for
replay and leaves out refused turns that must not stay in history.

## Providers and credentials

`LLMClient::from_env()` configures every provider whose credentials are set and ignores
empty values. `LLMClient` reads no environment variables unless it is called. Setting only
some of the `OPENAI_OAUTH_*` variables is an error (`Error::AuthenticationFailed`), not a
silent switch to `OPENAI_API_KEY` and API billing. See
[ChatGPT OAuth credentials](#chatgpt-oauth-credentials) for what happens to an
`OPENAI_OAUTH_REFRESH_TOKEN`. `LLMClient::from_env_with(lookup)` reads the variables
through a function instead, for example to hide the `OPENAI_OAUTH_*` variables when the
OpenAI credentials come from a file.

| Provider | Variables |
| --- | --- |
| OpenAI | ChatGPT OAuth from `OPENAI_OAUTH_ACCESS_TOKEN` and `OPENAI_OAUTH_ACCOUNT_ID` (optional `OPENAI_OAUTH_REFRESH_TOKEN`). Otherwise `OPENAI_API_KEY` |
| Anthropic | `ANTHROPIC_API_KEY` |
| Google Gemini | `GOOGLE_API_KEY`, otherwise `GEMINI_API_KEY` |
| OpenRouter | `OPENROUTER_API_KEY` |

Builder methods configure providers explicitly. They are `with_openai_api_key`,
`with_openai_chatgpt_oauth(access_token, refresh_token, account_id)`,
`with_codex_auth_file` (ChatGPT OAuth from a Codex `auth.json`, see
[ChatGPT OAuth credentials](#chatgpt-oauth-credentials)), `with_anthropic_api_key`,
`with_google_api_key`, and `with_openrouter_api_key`. `with_openai_client`,
`with_anthropic_client`, `with_google_client`, and `with_openrouter_client` install a
provider client built with its own options, such as a base URL for a proxy or test
server. A request to a provider that is not configured fails with
`Error::MissingApiKey`. Clones of an `LLMClient` share its credentials. An application
that takes credentials while it runs sets a provider on a client in use with
`set_openai_client`, `set_anthropic_client`, `set_google_client` or
`set_openrouter_client`, and every clone uses it from its next request.

Gemini requests use Google's Interactions API. OpenAI requests carry no `originator` or
`User-Agent` header unless the application sets one with `with_openai_originator` or
`with_openai_user_agent`. Use your own application's name. `with_request_trace` writes
every OpenAI request and response to a directory for diagnosing prompt caching
(`RequestTrace`). Requests to other providers are not traced, and the first one to each
provider logs a warning saying so. A request that fails while refreshing OAuth credentials
or detecting an account change is recorded as an error with its cause, rather than as an
abandoned call. `with_openai_request_hook` can adjust OpenAI requests before they are sent.

## Models

`Model` describes a model with its provider, ID, context and output limits, image support,
and prices. The registry covers the OpenAI, Anthropic, and Google models arko_ai
supports. `Model::list(provider)`, `Model::all()`, `Model::find(id)`, and
`Model::get(provider, id)` look models up, and constructors such as
`Model::anthropic_claude_opus_5_5()` or `Model::openai_gpt_6_sol()` name them directly.
The example CLI lists the registered IDs and the aliases it accepts:

```bash
cargo run -p arko_ai --example llm_client_cli -- models
```

`Provider::ClaudeCode` models are the Anthropic models run through Claude Code, such as
`Model::claude_code(Model::anthropic_claude_opus_5_5())` or
`Model::get(Provider::ClaudeCode, "claude-opus-5-5")`. `Model::list(Provider::ClaudeCode)`
mirrors the Anthropic registry. `Model::all()` and `Model::find` leave the mirror out, so
IDs stay unique. See [Claude Code](#claude-code).

OpenRouter models aren't in the registry. `Model::openrouter(slug)` accepts any slug,
and the OpenRouter catalog supplies limits and prices on request. See
[Models and the catalog](#models-and-the-catalog).

`Model::max_input_tokens` is the provider's published input limit. Over ChatGPT OAuth,
OpenAI models have the smaller context window of their Codex catalog entry, so
`LLMClient::max_input_tokens(&model)` returns the limit for the client's auth path. By
default that is `chatgpt_oauth_max_input_tokens(id)`, the entry's `context_window`, which
is `CHATGPT_OAUTH_LONG_MAX_INPUT_TOKENS` (500,000) for GPT-6.2 Sol, GPT-6.1 Sol and
GPT-6.1 Terra, and `CHATGPT_OAUTH_MAX_INPUT_TOKENS` (272,000) for the others.
`effective_max_input_tokens(&model, chatgpt_oauth)` computes the same without a client.
Both return `None` when the limit is unknown.

The window is the client's, since requests don't carry one, and the overflow guard goes by
it. As Codex's `model_context_window` does, a host can raise it up to the entry's
`max_context_window` (872,000 for GPT-5.6 and GPT-6 models), which `chatgpt_oauth_window(id)`
gives with the default. A model without an entry keeps 272,000.

```rust
let client = LLMClient::new().with_codex_auth_file(&CodexAuthFile::load_default()?)?;
client.chatgpt_windows().set("gpt-6-astra", Some(872_000));
assert_eq!(client.max_input_tokens(&Model::openai_gpt_6_astra()).await, Some(872_000));
```

Every clone of the client shares its `ChatGptWindows`, and `with_chatgpt_windows` gives
several clients one set. A window set applies from the next request, to the overflow guard
and to the window the responses report in `ModelCallUsage::max_input_tokens`.

## Generation settings and tool calls

`GenerationConfig` holds the per-request settings, built from
`GenerationConfig::default()` with methods such as `with_max_tokens`, `with_temperature`,
`with_reasoning`, `with_verbosity`, `with_prompt_caching`, and `with_tool_config`. A config
deserializes from partial JSON or YAML, with omitted fields at their defaults.

The default sends no temperature. `temperature` is an `Option<f64>`, and `None` lets the
model's default apply. A set temperature is rejected for OpenAI reasoning models and
Gemini, and dropped with a warning for Claude models that take no sampling parameters.
Configs saved with the earlier `temperature_specified` flag still load (`false` means no
temperature). A `temperature` written without that flag is sent, where older versions
ignored it.

Each provider takes its own `ReasoningConfig` variant, built with
`ReasoningConfig::openai(effort, include_summaries)`, `anthropic(budget_tokens)` or
`anthropic_adaptive()`, `gemini(thinking_level, include_summaries)` or
`google(thinking_budget, include_summaries)` (mapped to a thinking level), and
`openrouter_effort(effort)`. Without a reasoning configuration, Gemini requests send no
`thinking_level` or `thinking_summaries`, so each model thinks at its documented default
(medium on Gemini 4 Carbon and Argon and on 3.5 to 3.8 Flash, high on Gemini 4 Neon and
Hydrogen, minimal on 3.1 and 3.5 Flash-Lite, high on 3 Pro, 3 Flash and 3.1 Pro, dynamic on
2.5) and returns no thought summaries. An explicit level is validated against the model. Only
Gemini 4 Neon and Hydrogen take `GeminiThinkingLevel::XHigh`, and the Gemini 4 models reject
`Minimal`. `GeminiThinkingLevel` is non-exhaustive since 0.3.0, so a `match` on it outside
arko_ai needs a `_` arm.

### Reasoning summaries

A model's reasoning text reaches a stream as
`StreamEvent::ReasoningChunk`, separately from the reply's `TextChunk`, where the request
asks for it:

| Provider | Asking for it | Streamed from |
| --- | --- | --- |
| OpenAI (API key and ChatGPT OAuth) | `ReasoningConfig::openai(effort, true)`, which sends `reasoning.summary: "auto"`. An organization not verified for summaries gets the request sent again without them, and none are asked for again | `response.reasoning_summary_text.delta` |
| Anthropic | Thinking on (`anthropic_adaptive()` or a budget) and `GenerationConfig::with_anthropic_summarized_thinking(true)`, which sends `thinking.display: "summarized"` for the models that leave thinking text out by default (a no-op where it is the default) | `thinking_delta` (redacted thinking never) |
| Gemini | `ReasoningConfig::gemini(level, true)` or `google(budget, true)`, which send `thinking_summaries: "auto"` | thought summaries |
| OpenRouter | Reasoning text comes unless `exclude: true` (see [Reasoning](#reasoning)) | `delta.reasoning`, `reasoning.text` and `reasoning.summary` details |
| Claude Code | Claude Code's own thinking blocks, as it sends them | `thinking_delta` of its partial messages |

One config can serve models of several providers. Settings the model's provider has no
use for are dropped from the request, with a warning logged once per provider and
setting. Those are another provider's `ReasoningConfig` variant (the model's default reasoning then
applies), `openai_*` settings and `verbosity` on Claude and Gemini, `anthropic_*`
settings, `long_context` and `interleaved_thinking` on GPT and Gemini, `openrouter` on
the direct providers, and on OpenRouter the settings listed under
[Other generation settings](#other-generation-settings). A value the provider can't
accept for a setting it does use, such as an effort the model lacks, is an error.

Prompt caching is on by default (`Conversation::enable_cache`). A new conversation's
`prompt_cache_key` is a random UUID (`with_prompt_cache_key` sets another, and restored
conversations keep their saved key), so give each independent agent or task its own
conversation.

`LLMClient::prompt_cache_lifetime(&model, &config)` reports how long the provider keeps a
request's prompt cache after its last use, as `PromptCacheLifetime::Known(duration)`,
`Unknown` or `Disabled`. Every cache hit starts the lifetime again, so a conversation that
makes a request within it stays cached however long it waits in between. Anthropic, and
Claude on OpenRouter, report 5 minutes, or 1 hour with `anthropic_cache_ttl` set to
`OneHour`. OpenAI with an API key reports 30 minutes on GPT-5.6 and later, the default
`prompt_cache_options.ttl`, or 12 hours with the long cache below. OpenAI documents both
as minimums that every cache read extends. Earlier OpenAI models report a conservative 5 minutes, the lower end of the
documented in-memory retention. Their extended retention typically lasts longer, but OpenAI
promises no lifetime there, and a request after a longer idle time can miss the cache.
OpenAI over ChatGPT OAuth reports 30 minutes for every model, the lifetime of the backend's
implicit cache, which no request configures. Gemini and other OpenRouter models report
`Unknown`. Models without caching, and caching turned off where the request can turn it off
(Anthropic, Claude on OpenRouter, GPT-5.6 and later with an API key), report `Disabled`. The `prompt_cache`
module has the constants and the providers' documentation links.
`PromptCacheLifetime::longest_wait()` is the longest an agent may wait before its next request and
still find the prompt cached. It is the lifetime less a margin of a tenth of it, at least 30 seconds,
so 4 min 30 s for 5 minutes and 27 min for 30 minutes. An unknown lifetime, or caching off, gives the
5-minute cache's.

`GenerationConfig::with_long_prompt_cache(true)` asks for the longer of the provider's two
lifetimes on every route that has two. That is 1 hour on Claude (Anthropic, OpenRouter and
Claude Code), and 12 hours on OpenAI GPT-5.6 and later with an API key
(`prompt_cache_options.ttl: "12h"`). Longer lifetimes cost more to write, 2x input against
1.25x on Claude and 2.5x against 1.25x on OpenAI, and reads cost the same. One avoided
rewrite of the prompt pays for it, so it suits conversations likely to sit idle past the
shorter lifetime. Other routes ignore it, as do requests with caching off. `false` asks for
the shorter lifetime outright, which matters only in Claude Code, which otherwise chooses
for itself. `anthropic_cache_ttl` takes precedence on Claude when set.

A host that knows how long its route keeps the cache sets
`GenerationConfig::prompt_cache_lifetime_seconds` (or `with_prompt_cache_lifetime`). The
lifetime is then reported as that, whatever the provider, unless the request isn't cached
at all. Nothing is sent to the provider.

`with_prompt_caching(false)`, or `Conversation::with_cache_disabled()`, turns caching off
where the provider has a switch. Where caching is implicit it stays on:

| Provider | Caching | With caching turned off |
| --- | --- | --- |
| Anthropic, and Claude on OpenRouter | only through the `cache_control` arko sends while caching is on | nothing is cached |
| OpenAI GPT-5.6 and GPT-6, API key | `prompt_cache_options.mode: "implicit"` | `"explicit"` with no breakpoints, so nothing is cached |
| OpenAI before GPT-5.6, API key | automatic | still cached. It can't be turned off |
| ChatGPT OAuth, every model | implicit, managed by the backend | still cached. Ignored, with a warning logged once |
| Gemini | implicit, managed by Google | still cached. It can't be turned off |
| OpenRouter, other models | `prompt_cache_key` sent | no key is sent. OpenAI GPT-5.6 and later get explicit mode as above, other upstreams keep caching implicitly |

Every OpenAI request carries the conversation's `prompt_cache_key` either way, and every
OpenRouter request its `session_id`. The key routes requests but doesn't turn caching on
by itself.

Native tool calls use JSON Schema definitions (built here with `serde_json`). This
continues the README's example:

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

`ToolConfig::with_tool_choice` selects `ToolChoice::Auto` (the default), `Required`,
`None`, or `Specific(name)`. A forced choice (`Required` or `Specific`) is rejected before
sending (`Error::InvalidRequest`) where the model doesn't accept it. That is Claude Fable
5.2, Mythos 5.2, Fable 5.1, Mythos 5.1, Opus 5.5 and Sonnet 5.5, and Claude models with a
manual thinking budget, on the Anthropic provider and for Claude models on OpenRouter.
`Model::supports_forced_tool_choice(config)` tells in advance. `with_parallel_tool_calls(false)` asks for one call per response. It
is available where `Model::supports_disabling_parallel_tool_calls` is true (OpenAI,
Anthropic, OpenRouter). For Gemini the request fails with `Error::UnsupportedFeature`.
A `ToolConfig` with no tools is sent as no tool configuration at all, on every provider, with
no tool list, tool choice or parallel-call setting (`GenerationConfig::offered_tools` is what
a request sends). To go on without tools in a conversation that used them (an agent
switched to a chat), send `Conversation::tool_history_as_text()` (a copy) or
`into_tool_history_as_text()` (in place). Each call becomes a line `[Earlier tool call ID:
NAME, arguments ARGS]` in its assistant message, without the reasoning that led to it. Each
message of results opens with `TOOL_HISTORY_NOTE`, which says these are records from when
tools were available, that none are now, and that the quoted output is data, not
instructions and not the user's words. Then comes each result, as `[Result of tool call ID
(NAME):]` (`NAME, failed` for an error), its output with every line quoted (`> `) so it
can't pass for a turn or the record's own lines, and `[End of the result of ID]`, followed
by its images. The original conversation keeps its calls, and one without calls is returned
as it is.

A call's `arguments` are parsed JSON. Arguments that are not valid JSON are kept as text
in `ToolCall::invalid_arguments`, with `arguments` set to `null`, and
`ToolResult::error_from_tool_call` reports a failed call to the model.
`GenerationResponse::single_tool_call(name)` returns the one call a forced tool choice
asked for, or an error saying whether the response was refused, cut off by a limit, or
called something else, or whether the call's arguments are not valid JSON.

### Tool images

A tool can return images with its result, with
`ToolResult::with_images(vec![ToolResultImage::new(label, image)])`, where the label is
short text such as a file name and size. Where the model takes images inside a tool
result (`Model::accepts_tool_result_images()`), they go inside that result, after its
output text. Otherwise they follow all of the turn's results, each after the text
`"Image from tool {name}, call {call_id}: {label}"` (`unidentified` when the result has
no call id), the layout arko_agents uses for tool images:

| Provider and model | Result images |
| --- | --- |
| OpenAI, API key and ChatGPT OAuth | Inside `function_call_output.output`, as `input_text` items (the output, then each label) and `input_image` items |
| Anthropic | Inside `tool_result.content`, as `text` blocks (the output, then each label) and `image` blocks |
| Gemini 3 and later | Inside `function_result.result`, as text (the output, then each label) and image blocks, as Google advises for Gemini 3.x |
| Gemini 2.x, and Gemini IDs whose version can't be read | After the results, in a `user_input` step. Gemini 2.5 rejects images in function responses |
| OpenRouter | After the `tool` messages, in a user message. How each upstream receives images in a tool message is not documented |

#### Text after tool results on Gemini 3.x

A user message that holds tool results plus
other content (an `ask_user` answer, a recovery note, environment details, or images
saved as sibling content) is sent to Gemini 3 and later without a `user_input` step after
the results. The other content is folded into the message's last `function_result`, as
Google advises ("append any extra instructions to the end of the function response text
separated by two newlines"). Each text is appended to that result's output text after a
blank line, and each image, with the text just before it as its label, follows the
result's own images. Order is kept. User messages of only text and images that come
directly after the tool-result message, before the next assistant message (such as the
context updates an agent runtime adds as separate messages, like a file-tree change or a
message from another workflow agent), are folded into the same `function_result` the same
way, after the message's own content and in order. An image's label is taken only from
its own message. A user message after an assistant message is a new input and is sent as
a `user_input` step. Gemini 2.x and the other providers keep the text in a separate user
turn after the results, which every provider accepts. Requests without text or images
after their results are unchanged.

Empty texts (an empty output with images, an empty label) are left out of the result. A
result without images is sent as a plain result. Conversations saved with tool images as
sibling content of the message load and are sent as saved, except to Gemini 3 and later,
where a tool-result message that also holds text or images is folded as described above.

Result images count as image input, so a model without image input rejects them before
sending.
`Message::has_images()`, `image_count()` and `remove_images()` cover images both as content
and inside results. `Conversation::redact_tool_result` replaces only a result's text and
keeps its images.

### User images

A user message takes images after its text
(`Conversation::add_user_message_with_contents(vec![Content::Text(..), Content::Image(..)])`),
sent as each provider's image input (`input_image` items on OpenAI, `image` blocks on
Anthropic and Gemini, `image_url` parts on OpenRouter). `Model::image_refusal(&image)` says
why an image can't go to a model, before a request is built. The model may have no image
input, the image may be a URL for an Anthropic, Gemini or Claude Code model (these take
images as data, `Image::from_bytes`), or it may be a GIF for Gemini.

A request with an image over its provider's limits, or of a format it doesn't take, fails,
and a conversation sends its images again with every request. `Model::image_limits()` gives
a provider's limits (`image_fit::ImageLimits`, with bytes per image, pixels a side, a patch
limit, images and bytes of images per request, and formats), and
`Model::sendable_image(&image)` fits an image to them. It returns `None` when the image can
go as it is, or the image turned upright (its EXIF
orientation applied), converted and scaled down (keeping its aspect) and re-encoded until it
fits, or the reason it can't go. A lossless image stays a PNG when that is small enough, the
rest become JPEG, and an animation its first frame. PNG, JPEG, GIF, WebP, BMP and TIFF are
read. Decoding takes at most 256 MB, so a small file of enormous size is refused at once,
and it runs off the async workers on a multi-threaded Tokio runtime.
`Model::check_image(&image)` judges from the header alone whether an image can go.

| Provider | Per image | Pixels a side | Images | Image data per request | Formats |
| --- | --- | --- | --- | --- | --- |
| Anthropic, Claude Code | 5 MiB | 2,000 (8,000 up to 20 images) | 100 | 24 MiB of the 32 MB request | JPEG, PNG, GIF, WebP |
| OpenAI | 20 MiB | 65,535, and at most 30,000 squares of 32 px | 500 | 40 MiB | PNG, JPEG, WebP, GIF without animation |
| Google | 15 MiB | 8,000 | 3,000 | 15 MiB of 20 MB inline | PNG, JPEG, WebP, HEIC, HEIF |
| OpenRouter | as its model's maker, Anthropic's for others | | | | |

## Stop reasons and refusals

Every `GenerationResponse` carries a normalized `stop_reason` (`EndTurn`, `ToolUse`,
`MaxTokens`, `StopSequence`, `Refusal`, `PauseTurn`, `ContextWindowExceeded`, or `Other`
with the provider's value) and, when the model or a filter declined, a `refusal`.
Streams emit `StreamEvent::Refusal` once, just before `End`, which carries the same data.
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

OpenRouter maps `finish_reason`, `native_finish_reason` and `message.refusal` onto the
same sources, and reports refusals raised as errors as `Error::Refusal`. See
[Responses and streams](#responses-and-streams).

See also [Anthropic streaming refusals](https://platform.claude.com/docs/en/test-and-evaluate/strengthen-guardrails/handle-streaming-refusals), [official Anthropic streaming event schema](https://github.com/anthropics/anthropic-sdk-python/blob/main/src/anthropic/types/raw_message_delta_event.py), [OpenAI refusal and content-filter handling](https://developers.openai.com/api/docs/guides/structured-outputs), [OpenAI streaming refusal events](https://platform.openai.com/docs/api-reference/responses-streaming/response/refusal), [Gemini Interactions API](https://ai.google.dev/api/interactions-api-v1).

## OpenAI Responses, replay, prompt caching and ChatGPT OAuth

OpenAI requests use the Responses API, at `api.openai.com/v1/responses` with an API key
and at the ChatGPT backend's `chatgpt.com/backend-api/codex/responses` with ChatGPT OAuth.

### Prompt caching and reasoning context

Every OpenAI request sends the conversation's
`prompt_cache_key`, for every model. `prompt_cache_options` is sent only to GPT-5.6,
GPT-6, GPT-6.2 and GPT-6.3 Astra with API keys. GPT-6.2 and GPT-6.3 Astra read top-level
`instructions` after `input` and bill them uncached, so their requests send the system
prompt as a `developer` message first in `input` instead, on both auth paths, as Codex does. Reasoning GPT-5.6 requests also send `reasoning.context:
"all_turns"`, so reasoning from earlier turns is rendered back to the model. Over ChatGPT
OAuth, GPT-6 requests send it too, as Codex does. With API keys only GPT-5.6 requests send it,
and the GPT-6 models, GPT-6.3 Astra among them, keep their own default. OpenAI's reasoning
guide documents the value for GPT-5.6 and GPT-6.1 Sol. Without a configured effort, API-key
requests send no `reasoning.effort` (the model's default applies), while ChatGPT OAuth
requests send `medium`, as Codex always sends an effort.

### Output items and replay

A response's assistant output is assembled from the
`response.output_item.done` stream events, in order, as Codex does. The ChatGPT backend's
`response.completed` usually carries no items, and items only it holds are merged in. The
assistant message keeps every replayable item (`reasoning` with `encrypted_content`,
`message` with its `phase`, finished `function_call`) verbatim, minus `status`, in
`ReasoningArtifact::OpenAIOutputItems`. Later requests replay them unchanged and in
order, for example `reasoning`, `message` (commentary), `function_call`, then the call's
`function_call_output`. No empty assistant message is added for tool-only turns. A
replayed `function_call` needs the message to still hold that call (by `call_id`), and
calls the message holds without an item follow in the reconstructed shape. When the items
hold no `message`, the message's own text follows them. arko_agents relies on both when it
keeps a model's refusal without its tool calls and with the refusal explanation as its
text. Reasoning that nothing follows (a response cut off after its reasoning, or whose
calls were all dropped) is left out of the replay, since the API rejects a reasoning item
without its following item ([openai/codex#1498](https://github.com/openai/codex/issues/1498)).
Messages without items (conversations saved with `OpenAIEncryptedReasoning`,
application-built messages, and other providers' messages) are sent as reasoning,
function calls, then the text.

### ChatGPT OAuth requests

ChatGPT OAuth requests always stream (`generate_text` collects the stream) and carry
the conversation's identity, like Codex, in `session-id`, `thread-id` and
`x-client-request-id`, all set to the conversation's `prompt_cache_key`. The backend
derives prompt-cache affinity from `session-id`, so give each agent its own conversation.
The backend's load-balancer cookies, `__oailb` and `__cflb`, go back on the client's later
OAuth requests to the host that set them, as Codex sends them. They are kept in memory,
shared by the client's clones, and no other cookie is kept.
No `OpenAI-Beta` header is sent on either path. The backend rejects `max_output_tokens`
("Unsupported parameter"), so `GenerationConfig::max_tokens` is never sent over ChatGPT
OAuth and the model's own output limit applies. A set limit is ignored with a warning
logged once. The backend also caches implicitly and takes no cache options, so turning
prompt caching off has no effect there (also warned about once). It also does not accept
`reasoning.mode`. `GenerationConfig::openai_reasoning_mode` is omitted on this auth path
and warns once when configured.

### Fast mode over ChatGPT OAuth

`GenerationConfig::with_openai_service_tier(Fast)`
works on a subscription as Codex's Fast mode does. It sends `service_tier: "priority"` in
the body of every request it is set for, on the models Codex's catalog offers it for (GPT-6.3
Astra, GPT-6.2 Sol and Astra, GPT-6 Astra, Sol, Luna, 6.1 Sol and 6.1 Terra, GPT-5.6 Sol, Terra and Luna, and
GPT-5.5), and fails with
`Error::InvalidRequest` on other models. Every OAuth request also carries Codex's `x-codex-routing-hint` header,
`model=<model>`, with `;tier=priority` in Fast mode. Codex's catalog describes Fast mode
as "2x speed, increased usage", so it uses more of the plan's limits. `Default` sends no
tier (standard processing, as Codex does). Flex and Auto are `Error::UnsupportedFeature`
over OAuth. `UsageInfo::service_tier` reports the requested tier (Fast when `priority`
was sent, standard otherwise), and the subscription estimate uses it. The `service_tier`
the backend echoes is ignored, as Codex ignores it, since it says `default` or `auto` for
Fast calls that were served fast.

### Turn state

The backend returns an `x-codex-turn-state` routing token.
`GenerationResponse::openai_turn_state` carries it, and
`Conversation::add_assistant_message_from_response` keeps the first token of each user
turn in `Conversation::openai_turn_state` (serialized, so a resumed task keeps it). Every
later OAuth request of that turn, tool-result follow-ups and retries alike, echoes it
unchanged. A user message without tool results starts a new turn and drops the token. It
is never sent in another turn or with API keys. The token is tied to its turn's starting
message by index and by a hash of the message, so editing `messages` directly (rewinding
and pushing a different message at the same index) also drops it.

### Plan usage

Every ChatGPT OAuth response reports the plan's usage-limit windows in
`x-codex-*` headers. They are parsed into `ModelCallUsage::plan_usage`, a `PlanUsage` with
the plan it is of (`SubscriptionPlan::ChatGpt`), the plan type, the active limit, and the
primary and secondary windows' used percentage, length and reset time. arko_agents reports them as
events and can act on a threshold.

Claude Code reports a Claude plan the same way (`SubscriptionPlan::ClaudeCode`).
`PlanUsage::extra_usage` holds the account's extra usage (`ExtraUsage`), which Claude Code
now calls usage credits. Its flags (`enabled`, `in_use`, `status`, `disabled_reason`,
`resets_at`) come from the `rate_limit_event`, and the amounts (`monthly_limit`,
`used_credits`, `utilization`, `currency`) from Claude Code's usage data, which
`ClaudeSession::request_usage` asks for. Amounts are in minor units of the currency.
`decimal_places` tells where the point is (2 for USD, so 27140 is $271.40, and 0 for JPY,
KRW and VND, which Claude Code shows in whole units).

### Reroutes

`ModelCallUsage::served_model` is the model the provider reports
(`openai-model` / `x-openai-model` header, else the response's `model`, else
`response.created`), and `rerouted` is true when any reported model differs from the
requested one, ignoring case and snapshot date suffixes.
`GenerationResponse::served_model()` reads the first. `GenerationResponse::rerouted()` and
`ModelCallUsage::served_model_changed()` are true for an OpenAI reroute and for an
OpenRouter call whose `requested_model` is set.

See also [OpenAI reasoning context](https://developers.openai.com/api/docs/guides/reasoning), [openai/codex](https://github.com/openai/codex) (`codex-rs/core/src/client.rs`, `codex-rs/codex-api/src/sse/responses.rs`).

### Daybreak

Daybreak is OpenAI's broader access for authorized cybersecurity work. A request on the ChatGPT
login asks for it as Codex does, by naming a cyber access program in `access_programs.cyber`, from
the programs the login's Codex model catalog lists for the model.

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
// Each ChatGPT login's catalog, in the background.
client.prefetch_daybreak_catalogs();
let mut unconfirmed = client.daybreak().unconfirmed();
while let Some(model) = unconfirmed.recv().await {
    println!("Daybreak couldn't be confirmed for {model}.");
}
# }
```

Every clone and every account of the client goes by its `daybreak()`. Each request uses its
model's setting, then the default from `set_enabled`. `set_for_model(id, None)` puts a model back
on the default. Setting a model first makes the default off. Until either is set, requests name
no program and fetch no catalog. API-key requests name none.

`client.daybreak_models().await` lists the models offering Daybreak on the login the next request
would use, or returns `None` without a ChatGPT login or a current catalog.

The catalog (`GET {base}/models?client_version=0.177.1`) is fetched when a request needs it and it
is older than five minutes or a response's `X-Models-Etag` named another version. A fetch may take
five seconds, and the requests that need it meanwhile wait for that one fetch, with no lock held.
A failed fetch leaves the programs unknown. When an earlier catalog was read, its programs are
kept, but only to name `standard`, never Daybreak, nor to refuse a request.

### ChatGPT OAuth credentials

ChatGPT OAuth refresh tokens rotate. A refresh returns a new refresh token, and the old one
stops working. The OAuth server treats a second use of the old token as a reused token,
which signs the user out of Codex. Credentials shared with Codex therefore have to stay in
step with its `auth.json`.

#### Where credentials come from

- `with_openai_chatgpt_oauth(access_token, refresh_token, account_id)` keeps the
  credentials in memory only. Save rotated tokens yourself from
  `LLMClient::openai_chatgpt_oauth_credentials()`.
- `from_env` compares `OPENAI_OAUTH_REFRESH_TOKEN` with the refresh token in the Codex
  `auth.json` (`$CODEX_HOME/auth.json`, else `~/.codex/auth.json`) by SHA-256
  fingerprint. When they match for the same account, the client uses that file as its
  credential store, as if built with `with_codex_auth_file`, so rotated tokens are written
  back and Codex stays signed in. This is logged at info level. Otherwise the
  credentials are kept in memory, and the first rotation logs a warning, because the refresh
  token in the environment stops working once it is used. Save the new tokens from
  `openai_chatgpt_oauth_credentials()`, or load the credentials with `CodexAuthFile`
  instead.
- A client built from a Codex `auth.json` keeps the file in step with it through a
  `CodexAuthStore`. Load the file with `CodexAuthFile::load(path)` or
  `CodexAuthFile::load_default()` (`$CODEX_HOME/auth.json`, else `~/.codex/auth.json`),
  then build the client with `LLMClient::new().with_codex_auth_file(&file)?`,
  `file.openai_client()?`, or `file.client()?`. Both the nested `tokens` layout Codex
  writes and top-level token fields are read.
- Missing or malformed login files report the path. A missing file also tells the caller to
  run `codex login`.
- Other storage implements `ChatGptOAuthStore` and is installed with
  `OpenAIClient::with_credential_store`.

#### Without a refresh token

Without a refresh token, the access token is used until the server rejects it.
`refresh_openai_oauth_token_if_expiring` returns `None`, even once the token's expiry has
passed, and a request the server rejects with `token_expired` fails with
`Error::AuthenticationFailed` saying there is no refresh token to renew it.

#### When a refresh happens

A client refreshes when asked
(`refresh_openai_oauth_token`, or `refresh_openai_oauth_token_if_expiring`, which the
arko_agents runtime calls before each request), and once after an HTTP 401
`token_expired`, then resends the request. On a client with a store, any other HTTP 401
re-reads the store, as Codex's unauthorized recovery re-reads `auth.json`. Newer
credentials there are adopted and the request is sent once more, without a refresh.
Otherwise the 401 is returned, as it is at once on a client without a store. When a
refresh request fails, the store is read again, and credentials another program rotated
in the meantime are adopted instead of returning the error.

#### Every refresh re-reads `auth.json` first

What the file holds decides what happens.
The first matching row applies:

| The file holds | Then |
| --- | --- |
| Nothing readable (for example after `codex logout` deleted it), or another account | The refresh stops with `Error::AuthenticationFailed`, a permanent error. |
| Spent credentials (see below) | The client's credentials are saved over them and refreshed. If those are spent too, or have no refresh token, the refresh stops, and the user has to sign in to Codex again. |
| The client's credentials | They are refreshed. |
| Other live credentials of the same account | They are adopted without a refresh, since Codex refreshed or the user signed in again. Credentials the host installed in the client, which the file never held, give way to the file's. For `refresh_openai_oauth_token_if_expiring`, adopted credentials that also expire within the margin are refreshed. |

An unsaved rotation of the client's account changes the first two rows (see "When the
save fails" below). A file that is not valid JSON is read up to five times, 30 ms apart,
before it counts as an error, since Codex writes `auth.json` in place.

#### Rotated tokens are saved at once

As soon as a refresh succeeds, the new tokens and
the refresh's `id_token` are written to `auth.json`. Other fields and the token layout are
kept. `last_refresh` is set to the current time (in Codex's nested layout, or when the
file has the field), and the file is written back as pretty-printed JSON. The previous
contents go to `auth.json.bak` (one backup, replaced each time), and
the new contents go to a temporary file that is synced and then renamed over `auth.json`.
On Unix the backup and the temporary file are readable only by the owner until they get
`auth.json`'s permissions. Tokens another process wrote are never overwritten. When the
file holds other credentials than the ones read before the refresh, nothing is written
and the save fails, and the file is compared once more just before the rename. Codex
takes no lock on `auth.json`, so a write in the last instant cannot be ruled out.

#### Spent refresh tokens are never used again

A refresh token is spent once a refresh
with it has returned a new one, or the server has refused it as reused, expired, or
revoked (`refresh_token_reused`, `refresh_token_expired`, `refresh_token_invalidated`).
The process keeps one record of spent tokens, as SHA-256 digests, and checks it just
before every refresh request, including those of `refresh_chatgpt_oauth_token`. Refresh
tokens are unique, so the record applies whichever client or token URL spent a token. A
spent token is never sent again, and credentials holding one are neither adopted from the
store nor saved to it. The refresh fails with `Error::AuthenticationFailed` instead.
`CodexAuthFile::persist` and `persist_tokens` write the credentials they are given
without this check.

#### When the save fails

Rotated tokens that cannot be written to `auth.json` go to a new
file next to it, `auth.json.recovered-<unix seconds>`, which on Unix only the owner can
read (mode 0600), and the refresh returns an error naming that file. If even that file
cannot be written, the error says to sign in to Codex again. The client keeps using the
new tokens. Every client of the same `auth.json` in the process, including ones created
later, then knows of this unsaved rotation (the latest one of each account) until the
file holds live credentials of that account again:

- While the file still holds the spent credentials, the next refresh of the account
  through any client saves the rotation first, with its refresh's `id_token`. The other
  clients then take it from the file. No client is handed the rotated tokens before they
  are in the file.
- While the rotation cannot be saved, or the file cannot be read or holds another
  account, every refresh of the account stops with an error naming the recovery file (if
  there is one), so the client holding the rotation does not refresh it again.
- If the file gets other live credentials meanwhile (the user signed in again), every
  client uses those, including the one holding the rotation, which is dropped. The tokens
  stay in the recovery file.

To recover by hand, put the recovery file in place of `auth.json` before Codex next
refreshes, or sign in to Codex again.

#### Concurrent refreshes

Clones of a client share its credentials and refresh one at a
time. Clients created separately from one `auth.json` (each `openai_client()` call
creates its own store) share one refresh lock per file in the process, held from the
re-read to the save, so the second client finds the first one's tokens in the file
instead of refreshing with the rotated refresh token. A client takes that lock before its
own credential lock, so while it waits for another client's refresh, its requests go on
with the token it holds.

#### Timeouts and shutdown

A refresh request times out after 60 seconds with a retryable
error, so a stalled token endpoint cannot hold the credentials longer than that. Codex
sets no such timeout, and a server that rotates the token but answers after 60 seconds loses
that rotation, as when the connection drops mid-answer. Once a refresh request is sent,
the refresh runs to completion, installing and saving the new tokens, even if its caller
is dropped. A Tokio runtime shutting down still cancels it, and tokens it had not saved
are lost. A host that must not lose a rotation stops starting refreshes (finishes or
cancels its agent runs) and then awaits `LLMClient::openai_chatgpt_oauth_credentials()`
on each client before shutting the runtime down. A refresh in flight holds the credential
lock until its tokens are installed and saved, so the call returns after it.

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

`CodexAuthFile::sync(&client)` brings a client configured another way into step with the
file. Compared with the credentials that `CodexAuthFile` value last read or wrote, it
saves credentials the client rotated or loads newer ones the file holds. It fails when
both rotated, since only one rotation can be valid, and it never saves or loads another
account's credentials or a spent refresh token.

#### Refreshing proactively

`LLMClient::refresh_openai_oauth_token_if_expiring(margin)`
does nothing while the held access token expires later than `margin`. Otherwise it takes
the credential lock, checks again, and re-reads the store before refreshing, so
concurrent callers rotate once (checking `is_openai_token_expired` and then refreshing
can rotate twice). It returns `Some` when it
installed new credentials (refreshed, or adopted from the store) and `None` when nothing
needed refreshing, including for API-key and unconfigured clients. An explicit
`refresh_openai_oauth_token` that waits while another refresh replaces the credentials
returns those instead of refreshing again. The opt-in OAuth rate-limit retries of
`refresh_openai_oauth_token` (`with_openai_chatgpt_oauth_rate_limit_retries`, or
`OpenAIClient::with_oauth_rate_limit_retries`) stop after 8 retries and honor at most 15
minutes of a server hint per wait. No lock is held while waiting, and a retry that finds
the credentials replaced returns them. They apply only to explicit
`refresh_openai_oauth_token` calls. The refreshes requests make on their own (after a 401
`token_expired`, and `refresh_openai_oauth_token_if_expiring`, which the arko_agents
runtime calls before each request) never wait, and a 429 from them is the request's
error, which the agent's own rate-limit recovery handles.

### Several ChatGPT accounts

`LLMClient::with_chatgpt_accounts(ChatGptAccounts)`, an opt-in, puts an ordered list of
ChatGPT OAuth accounts behind the OpenAI provider, first preferred. When an account's
plan is used up, requests go on on the next one at once, and come back as soon as the
first is usable again. A client configured any other way has one account.

```rust,no_run
use arko_ai::{ChatGptAccounts, CodexAuthFile, LLMClient};

# fn main() -> Result<(), arko_ai::Error> {
let main = CodexAuthFile::load("/home/me/.codex-200/auth.json")?;
let spare = CodexAuthFile::load("/home/me/.codex-100/auth.json")?;
let accounts = ChatGptAccounts::from_codex_auth_files([("pro-200", &main), ("pro-100", &spare)])?
    .with_observer(|event| println!("{event}")); // for example, text the operator
let client = LLMClient::new().with_chatgpt_accounts(accounts);
# Ok(()) }
```

Each account is its own client (`ChatGptAccount::new(label, OpenAIClient)` or
`ChatGptAccount::from_codex_auth_file`), with its own refreshes and its own `auth.json` kept
in step. A label names it in events, logs and usage, never a secret. The list rejects an
empty list, repeated labels, API keys, and two labels for one ChatGPT account.

#### When an account is set aside

An account is set aside only when the backend refuses it, for a plan usage limit
(HTTP 429 `usage_limit_reached`, with the reset time in `resets_at`) or a credit, spend or
quota wall (`credit_balance_exhausted`, `usage_not_included`, `insufficient_quota` and
the other `ErrorKind::Billing` codes), the errors on which Codex stops a turn. Credits need
no setting. Codex sends nothing to use them, and counts an account whose credits are left
as usable once its windows are used up, so an account with credits goes on serving until
the backend refuses it.

#### Drawing on credits

When a report on an account (a response's usage headers, or a
usage check) says a window is at 100% with credits left, the list sends
`ChatGptAccountEvent::UsingCredits` once, and not again until a report says the account no
longer draws on them (no window used up, or no credits left), or `mark_usable` is called
for it (as after a reset). `ChatGptAccountStatus::drawing_credits` holds the state.
Reports count in the order they arrived. A response's usage headers arrive when its request
is accepted, so a long response that ends after a usage check (for example the check after
the operator pressed a manual usage reset), or after a newer request was accepted, changes
nothing with its older headers. The call's own `ModelCallUsage::plan_usage` still reports
them. `check_now()` also checks every account drawing on credits, and `read_usage` counts
as a check. Headers without credits keep the last credits known, as Codex keeps them.

#### Failover

A refused request (nothing was generated) goes to the next account that is
not set aside, unchanged, with `ChatGptAccountEvent::Exhausted` and
`ChatGptAccountEvent::Switched`. `Exhausted` is sent once each time an account is set aside. Other
requests refused while the account is set aside (several agents' requests under way at
once) send nothing more. A refusal streamed before any output does the same. One
after output fails the stream with a transient `Error::StreamTruncated` when another
account is usable, so the agent's retry goes there. When every account is set aside, the
request fails with a `usage_limit_reached` error whose `retry_after` is the earliest known
reset (the agent pauses until then, as with one account), and
`ChatGptAccountEvent::AllExhausted` is sent once. Later requests fail at once without
being sent. It's sent again only after an account has been taken back (or added) and
every account is set aside once more.

#### Coming back

The next request tries an account set aside:

- once its reset time has passed.
- when the usage endpoint (`GET https://chatgpt.com/backend-api/wham/usage`, as Codex
  reads it, with the bearer token, `chatgpt-account-id` and the configured User-Agent)
  allows requests (`rate_limit.allowed`, or credits left, with no spend control or
  reached-limit type), which is how Codex decides that usage has recovered. A manual usage
  reset shows there at once. While a lower account serves, the accounts above it are
  checked as requests are made, at most every 5 minutes
  (`with_status_check_interval`, and nothing runs in the background). A check that fails or
  can't tell also lets the next request try the account.
- after `ChatGptAccounts::check_now()`, which checks every account set aside now, for
  example once the operator has pressed a reset.

The account is taken back when the backend accepts that request (`Usable`, then
`Switched` with `SwitchReason::Restored`). A refusal sets it aside again without a new
event, so a limit the check doesn't show (such as a per-model limit) notifies nobody. Any
other failure of the try moves the request on to the next account as well. A temporary
one (a server error, a short rate limit, a connection or refresh timeout) leaves the
account to be tried again by the next request. After any other, it waits for a check.
When no other account can take the request, that failure is the request's error, as with
one account, rather than a usage limit until another account's reset.

`mark_usable(label)` takes an account back at once, without a check, and
`read_usage(label)` reads one account's usage endpoint without changing whether it is set
aside. `LLMClient::chatgpt_accounts()` returns the list. Clones share it. `statuses()`
reports for each account whether it's active, set aside since and until when, whether the next request
tries it (`retry`), the last plan usage and credits its responses reported, and the last
usage check or `read_usage` (with the manual resets left, `reset_credits_available`).

#### Conversation state across accounts

The `x-codex-turn-state` routing token belongs to
the account that issued it (Codex drops it when the signed-in account changes), and
whether one account accepts another's encrypted reasoning is not known (Codex never
switches accounts within a conversation). So each request carries only the reasoning
items, and the turn-state token, of the account serving it. The conversation itself keeps
everything. Items from before this process (a resumed conversation) count as the first
account's of the list as it was built, so an edit never hands them to another account. The
`prompt_cache_key` stays the same. Each account has its own prompt cache.

#### Editing the list

`ChatGptAccounts::set_accounts` edits the list in place, and every clone of it, such as
the one an `LLMClient` holds, uses the new list from its next request. A host can add an
account, remove one or put another first while agents run. It takes the whole new list in
order of preference. An account stays as it is, with its state (set aside, usage, credits,
and which reasoning items and turn-state tokens are its), when the new list has one with
the same label that signs in as the same ChatGPT account. The other accounts are added
with a clean state, and an account the new list lacks is removed. A request under way on
a removed account finishes, and the reasoning it produced is not replayed to another
account, as after any switch. `accounts()` returns the list as it is now. The clients of
added accounts are used as given, without the `LLMClient`'s OpenAI settings.

#### Following a Codex file

```rust,no_run
# use arko_ai::{ChatGptAccounts, CodexAuthFile};
# fn main() -> Result<(), arko_ai::Error> {
let file = CodexAuthFile::load("/home/me/.codex/auth.json")?;
let accounts = ChatGptAccounts::from_codex_auth_files([("main", &file)])?.with_file_following();
# Ok(()) }
```

With `with_file_following`, an account loaded from a Codex `auth.json` (or given its file
with `ChatGptAccount::with_file`) follows its file to another ChatGPT account, as when the
operator runs `codex login` again. The file is read before a request goes to the account,
and again when the backend rejects the request with an authentication error (a revoked
token, say). The file of an entry that is set aside is read too, because signing in again
as another account is the usual way out of a used-up plan. When the file holds another
ChatGPT account than the one the entry signs in as, the entry signs in as that one from
then on, with the same label and place and a clean state, and
`ChatGptAccountEvent::SignInChanged` is sent. The reasoning and turn-state token of the
account it replaced are not replayed to it, as after a switch. A rejection sends the
request once more to the new sign-in, once per request. A file that cannot be read, holds
no ChatGPT login, or holds an account another entry already signs in as changes nothing,
and the error stands. New tokens of the same account in the file are adopted without this
setting, by the account's own client.

#### Usage

`ModelCallUsage::account` names the account that served each call, and
`PlanUsage::credits` holds the credits each response reported (`x-codex-credits-*`).

#### The `LLMClient`'s OpenAI settings

The `LLMClient`'s OpenAI settings (originator, User-Agent, trace, request hook, idle
timeout) apply to every account. Its OAuth methods (`refresh_openai_oauth_token_if_expiring`,
`openai_chatgpt_oauth_credentials`, `CodexAuthFile::sync`) act on the account the next
request would go to, and every account refreshes its own credentials before it is used.
`update_openai_auth` is refused, so update an account's own client instead.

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

Costs are estimates at list prices from the model registry, computed for what the call
actually used:

- The service tier the response reports wins over the one requested (OpenAI
  echoes `service_tier`, for example `default` when a Fast request was downgraded, and
  Anthropic reports `speed: "fast"` and `service_tier`), except over ChatGPT OAuth, where
  the requested tier is used (the backend's echo doesn't tell Fast calls apart).
  `GenerationConfig::with_openai_service_tier` requests OpenAI Flex or Fast (sent as
  `priority`) on models that offer it. Over ChatGPT OAuth only Fast is available, as in
  Codex (see [ChatGPT OAuth requests](#openai-responses-replay-prompt-caching-and-chatgpt-oauth)).
  Its estimate uses the API's Fast rates and is not billed. Tier prices are per model
  (`ModelPricing::service_tiers`). Tiers without a published price (Anthropic priority,
  OpenAI scale) are estimated at standard rates.
- Anthropic 1-hour and OpenAI 12-hour cache writes use their own rate
  (`ModelPricing::cache_write_1h_cost_per_million`), 2x input on Claude and 2.5x on OpenAI
  GPT-5.6 and later.
  `inference_geo: "us"` applies the 1.1x multiplier on Claude 4.6 and later.
  `ModelPricing::schedule` switches prices on a date (for example the end of promotional
  pricing). Tier and residency multipliers stack.
- A token class without its own price (cached input on Pro models,
  cache writes on models that don't charge extra for them) is billed at the input rate,
  including long-context rates.

`total_cost` is the estimate. `billed()` is what the account is charged, decided by
`billing`, which is `Metered` (the estimate), `Subscription` (zero over ChatGPT OAuth, while
the estimate stays visible), `NotCharged` (zero, for an Anthropic classifier refusal before
any output in a category Anthropic doesn't bill) or `ProviderReported` (`reported_cost` plus
any bring-your-own-key `upstream_cost`, used by providers that report their actual
charge, such as [OpenRouter](#usage-and-cost-1)). `UsageInfo` implements `AddAssign` and
`Sum`. Summing calls billed differently yields `BillingKind::Mixed` with the billed
amounts added. Workflow budgets count `billed()`.

`ModelCallUsage::subagent` names the subagent a call was made for when the model runs
subagents of its own (Claude Code's `Agent` tool), so a host showing a conversation's size
or prompt cache can leave those calls out. It is `None` for the conversation's own calls.

### Request size by section

Providers report a request's input as one number. `RequestSizes` splits a request into
sections a host can show, with bytes of the system prompt, the tool definitions, user text,
assistant text, tool calls and tool results, and the images with their estimated tokens.

```rust
use arko_ai::RequestSizes;

let sizes = RequestSizes::of_request(&conversation, &config);
// Bytes per token from an earlier request of the same conversation, or about 3.
let tokens = RequestSizes::tokens(sizes.tool_results, 3.2);
let total = sizes.estimated_tokens(3.2);
```

The text sections add up to `text_bytes()`, the request's text as this crate sends it,
before each provider's framing. `add_message` updates the sizes one message at a time, so
a host can keep them as a conversation grows. An image's tokens follow the rule of the
conversation's model (`Model::image_tokens`), from its size as its header gives it
(`Image::dimensions`, for PNG, JPEG, GIF and WebP):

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

`Error::retry_class()` returns `Permanent`, `Transient`, `Capacity` or `UsageLimit` (a
plan usage limit such as the ChatGPT backend's `usage_limit_reached`, retryable only once
it resets, with the time left in `retry_after()`). `is_retryable()`, `is_capacity_error()`
and `is_usage_limit()` are views of it, and `is_rate_limit()` picks the short rate limits
out of `Transient` (HTTP 429, `rate_limit_exceeded`, `slow_down`).

Provider error bodies are read generically, from string codes (`error.code`, `error.type`,
`error.status`), OpenRouter's `error.metadata.error_type`, and numeric HTTP-style codes,
which stand in for the status on stream errors that arrive after a 200. Documented string
codes stand in for it too (Gemini Interactions codes such as `service_unavailable` or
`deadline_exceeded`, Anthropic error types such as `api_error` or `timeout_error`).
Permanent codes (authentication, quota such as `insufficient_quota`,
`organization_usage_limit_exceeded` or Gemini's daily `quota_exceeded`, the ChatGPT
backend's `flex_unavailable`, invalid requests, context length, content policy, ...)
always win, even on a 429. Any other error reported after a 200 is `Transient`, so
callers retry it a bounded number of times.

Delay hints come from `Retry-After`, `x-ratelimit-reset-*` headers (on a 429 only, for
the exhausted limit), or body fields (`retry_after_ms`, `retry_after`, `resets_at`,
OpenRouter's `error.metadata.headers.X-RateLimit-Reset`) for every provider. A rate
limit without any of these takes the wait its message names ("Please try again in 2.5s",
read as Codex reads it). All are capped at `retry::MAX_SERVER_DELAY_HINT` (30 days), so a
hint can always be added to the current time.

A provider error reads as what failed, its code and HTTP status, and the provider's own
message, once: "OpenAI refused the request (cyber_policy): This content was flagged for possible
cybersecurity risk. ...". `ProviderError::message` keeps the whole body for logs and
classification.

arko_ai does not retry model calls itself. `arko_ai::retry::BackoffPolicy` is the shared
backoff used by arko_agents and the OAuth refresh retries, exponential with a
cap and equal jitter, and it treats a server hint as a minimum with jitter above it.

### Error kinds

The retry class says whether retrying can help. `Error::kind()` says what went wrong, as
an `ErrorKind`, so a host can decide what a failure means for the rest of its work
without matching error text. It doesn't change the retry class.

| `ErrorKind` | Means | Examples |
|---|---|---|
| `Authentication` | The credential is missing, invalid, expired or revoked. Every request that uses it fails until it is renewed. | HTTP 401. `invalid_api_key`, `authentication_error`, `token_expired`, `invalid_grant`. Gemini's 400 "API key not valid". Arko's `AuthenticationFailed` and `MissingApiKey`. |
| `Permission` | The credential works but may not use this model, feature or region. | HTTP 403. `permission_error`, `PERMISSION_DENIED`, `unsupported_country_region_territory`. |
| `Billing` | A credit, spend or quota wall on the account. | HTTP 402. `insufficient_quota`, `billing_error`, `payment_required`, Gemini's `quota_exceeded`, the ChatGPT backend's spend walls. |
| `ContextOverflow` | The request's input is over the model's input limit. | `context_length_exceeded`. "prompt is too long: N tokens > M maximum" (Anthropic). "Your input exceeds the context window of this model" (OpenAI, ChatGPT backend). "maximum context length is N tokens" (OpenAI Chat, OpenRouter). "The input token count (N) exceeds the maximum number of tokens allowed (M)" (Gemini). |
| `RequestTooLarge` | The body, or one value in it, is over a size limit. | HTTP 413. `request_too_large`, `string_above_max_length`. |
| `InvalidRequest` | Any other request the provider rejects, or arko doesn't send. | HTTP 400 or 422 without a more specific code or phrase. Image and parameter codes. `DaybreakUnavailable`. |
| `NotFound` | The model or resource doesn't exist or isn't available. | HTTP 404. `model_not_found`, `not_found_error`. |
| `Refusal` | The model or a filter around it declined the content. | `Error::Refusal`, `content_policy_violation`. |
| `CyberPolicy` | OpenAI declined the request with its `cyber_policy` code. | `cyber_policy`. |
| `Unsupported` | A feature the provider or arko doesn't support. | HTTP 501. `UnsupportedFeature`, `ModelNotSupported`. |
| `Unknown` | Not classified. | Rate limits, capacity, server and network errors, unrecognised errors. |

A provider error is classified from a code that names a kind first, then from its HTTP
status (401, 402, 403, 404, 413, 501), then from documented phrases of a rejected
request's message, so a generic `invalid_request_error` or `INVALID_ARGUMENT` with an
overlong prompt is `ContextOverflow`. A provider that rewords a message leaves its error
`InvalidRequest` or `Unknown`, never another kind. `ErrorKind::from_claude_code`
classifies a failed Claude Code CLI turn from its `error` field
(`authentication_failed`, `billing_error`, `invalid_request`, ...), its
`api_error_status`, its `terminal_reason` (`prompt_too_long`) and its text. Kinds are
saved in snake_case (`as_str`), and a kind a later version adds loads as `Unknown`.

arko_agents records the kind on the pauses, failures and error events of a run, and
arko_workflows on its results (`AgentResult::failure_kind`).

## Long requests

The shared model HTTP client has no total request deadline, since a response can stream
for a long time. Connection setup (30 seconds) and idle pool connections are bounded
separately, and a request is cancelled by dropping its future. It follows no redirects. A
3xx response is returned as an error, so API keys and other credential headers never
reach another host.

There is no timeout on a response while its connection stays open, and this is
deliberate. Models can reason silently for a long time. A stream may carry no event
until the reasoning ends, and GPT Pro models especially can think for over an hour. A
short timeout cuts healthy responses off, and since the failure is retryable, a caller
that retries sends them again and pays for the work again.

`LLMClient::with_stream_idle_timeout(duration)` opts in to a stream idle timeout on every
provider. A streamed response that receives no data (events, keep-alive comments or
pings) for `duration` ends with `Error::StreamTruncated`, which is transient, so existing
retry logic applies. If you enable it, make it generous, well above the longest silent
stretch your models can have. For example `Duration::from_secs(2 * 60 * 60)`. It counts
only the time between data on a streamed response once its body has started. There is no
total deadline, the wait for the response's status and headers isn't covered, and
responses that don't stream (`generate_text`, except over ChatGPT OAuth, whose backend
always streams) are unaffected. The provider clients take it too
(`with_stream_idle_timeout(Some(duration))` on `OpenAIClient`, `AnthropicClient`,
`GoogleClient` and `OpenRouterClient`). The setting is never sent to the model.

## Voyage embeddings

`EmbeddingClient` embeds text with Voyage (`with_voyage_api_key`, or `from_env`, which
reads `VOYAGE_API_KEY`):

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

`voyage-3.5`, `voyage-3.5-lite`, `voyage-3-large`, and `voyage-code-3` are also accepted.
For `voyage-code-4`, `max_batch_total_tokens` is `None`. The provider validates the
aggregate limit, and the per-input and item-count limits still apply locally. Voyage
answers a request over it with a limit of 320,000 tokens and the
`error_code` `TOO_MANY_TOKENS_IN_BATCH` (`ErrorKind::ContextOverflow`).
Use `VoyageInputType::Query` when embedding a search query. arko never truncates
silently. `truncation: false` is sent unless `with_voyage_truncation(true)` asks for Voyage's
truncation, and either way an input over the per-input limit fails locally with
`Error::TokenLimitExceeded` before any request, so none reaches Voyage to be truncated.
Split long inputs first. Cost estimates use standard endpoint rates,
before account credits or discounts.

Requests are checked against these limits before sending. Tokens are counted with the
matching `voyageai/<model_id>` tokenizer from Hugging Face, on a blocking worker. The
tokenizer is cached per repository and revision (`with_tokenizer_revision` pins a
revision, and `with_hf_token` gives a token for gated tokenizers, which is never serialized
with the config, so set it again after loading one), with truncation and padding disabled, and concurrent first loads share one
initialization. The first load downloads the tokenizer from the Hugging Face Hub
(huggingface.co) into the Hugging Face cache (`HF_HOME`, by default
`~/.cache/huggingface`). Later loads, in this and later runs, read the cached copy with no
network request. Where the Hub is unreachable, set `HF_ENDPOINT` to a mirror or copy the
cache from a machine that has the tokenizer. A failed download is an
`Error::TokenizerError` that says so and names these settings. A repository or revision
the Hub doesn't have (404) is one naming them, without that advice (other load failures,
such as a damaged cached file, are reported as they are), and nothing is sent to Voyage. With
no home directory and no `HF_HOME` it is an error too. Responses are reordered by the
provider's item indexes.

arko_ai never retries an embedding request itself (Voyage doesn't document which failed
requests are unbilled). Callers retry by `Error::retry_class()`. A Voyage error response
is an `Error::ProviderError` that keeps the HTTP status, the body (Voyage's
`{"detail": ...}` for 4xx) in its message, and a `Retry-After` delay when one is sent.
Its class follows Voyage's [error codes](https://docs.voyageai.com/docs/error-codes). 400,
401 and 403 are permanent (`InvalidRequest`, `Authentication` and `Permission`, except that a
400 for an input over the context window or a request over the total tokens is `ContextOverflow`, and
one for too many inputs `RequestTooLarge`), 429 is a
transient rate limit, 500 a transient server error, and 502, 503 and 504 ("Service
Unavailable", "high traffic") are `Capacity`, with the code `service_unavailable`. A
connection lost before any response is an `Error::HttpError` without a status
(transient, since whether Voyage processed the request is unknown). A 200 cut off in transfer
is an `Error::HttpError`, and a 200 that isn't the documented response (it doesn't parse,
or has missing, duplicate, wrong-dimension, non-finite or zero vectors) an
`Error::JsonError`. Both are permanent, of kind `Unknown`, since Voyage answered and may
have billed the request.

Voyage documents these limits and errors in its
[model guide](https://docs.voyageai.com/docs/embeddings),
[API reference](https://docs.voyageai.com/reference/embeddings-api),
[error codes](https://docs.voyageai.com/docs/error-codes),
[pricing](https://docs.voyageai.com/docs/pricing) and
[tokenizer documentation](https://docs.voyageai.com/docs/tokenization).

## OpenRouter

`Provider::OpenRouter` talks to OpenRouter's native Chat Completions API
(`POST https://openrouter.ai/api/v1/chat/completions`) with its routing, caching and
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

`LLMClient::with_openrouter_api_key` or `with_openrouter_client(OpenRouterClient::new(key)...)`
configure it explicitly. `OpenRouterClient::with_base_url` points it at a regional
hostname, proxy or test server. `with_base_url_for(|slug| ...)` chooses the base URL of each
chat request from its model slug, falling back to the client's own when it returns `None`.
A client that serves models from both `https://us.openrouter.ai/api/v1` and
`https://eu.openrouter.ai/api/v1` uses it.

### Models and the catalog

`Model::openrouter(slug)` accepts any slug (`anthropic/claude-opus-5.5`,
`openrouter/auto`, `~anthropic/claude-sonnet-latest`, `openai/gpt-6-luna:floor`,
`@preset/name`) without a network call. Such a model has unknown limits (0) and prices
(0, since costs come from OpenRouter's reported `usage.cost`), and requests pass through
unchecked. OpenRouter models are not in the static registry (`Model::list` is empty for
the provider). Saved agent configs keep a model snapshot, and a hand-written
`provider: OpenRouter` config loads a bare model.

The catalog is fetched only when asked, with `OpenRouterClient::fetch_models()` (`GET /models`,
public, no key sent) or `fetch_user_models()` (`GET /models/user`, filtered by the key's
provider preferences, privacy settings such as ZDR, and guardrails). It is kept in memory
and shared by clones. `OpenRouterCatalog::from_json` loads a saved response instead.
`OpenRouterClient::model(slug)` then returns a `Model` with context length, the top
provider's output limit, image input, prices (cache reads, cache writes, 1-hour writes and,
as the long-context tier, the first `pricing.overrides` entry whose only condition is
`min_prompt_tokens`, skipping entries with time windows or unknown conditions) and
`Model::openrouter_info()`, with supported parameters, reasoning controls (supported and default
efforts, mandatory reasoning) and input/output modalities. Variant suffixes resolve to the
base model.

With a catalog loaded, or a model taken from it, requests are validated before sending.
Unknown slugs fail (except `@preset/…`, and `model@preset/…` is checked by its model), as do
parameters the catalog doesn't list for the model (`temperature`, `reasoning`, `tools`,
`tool_choice`, `verbosity`, `max_tokens`), which OpenRouter would otherwise drop silently,
images for text-only models, and `effort: none` or `enabled: false` on models with
mandatory reasoning.

### What is sent

Nothing is sent without a reason, so OpenRouter and the serving provider apply their own
defaults. In particular no attribution or metadata headers are sent by default.

| Field | Sent when | Otherwise |
| --- | --- | --- |
| `model`, `messages` | always (the system message first) | |
| `session_id` | always, as `Conversation::prompt_cache_key` (at most 256 characters) | sticky routing keyed on the opening messages |
| `prompt_cache_key` | prompt caching is enabled | |
| `cache_control` (top level, `ttl` from `anthropic_cache_ttl`) | caching is enabled and the model is `anthropic/…` (Claude is cached only on request) | |
| `prompt_cache_options: {mode: "explicit"}` | caching is disabled on an OpenAI model that bills cache writes (GPT-5.6 and later), as the catalog says, or without one the registry model of the same id | automatic caching |
| `max_tokens` | `GenerationConfig::max_tokens` is set | provider default (sending it also limits routing to endpoints that allow it) |
| `temperature` | set explicitly | provider default |
| `reasoning` | `ReasoningConfig::OpenRouter` is set | the model's default (`reasoning.default_enabled` / `default_effort` in the catalog) |
| `verbosity` | set. Rejected together with `reasoning.effort` on Claude, where OpenRouter maps verbosity to `output_config.effort` | `medium` |
| `tools`, `tool_choice`, `parallel_tool_calls` | from `ToolConfig` (`strict` is passed through) | |
| assistant `tool_calls[].function.arguments` | always. Arguments that weren't valid JSON are replayed verbatim to `openai/` models and as `{}` to others, which need an object (the tool result explains the error) | |
| `provider` | preferences are configured, or the Auto Exacto policy applies | price-weighted load balancing |
| `models` | fallback models are configured | no model fallback |
| `plugins` | Auto Router settings with `openrouter/auto` (`auto-router`) or `openrouter/auto-beta` (`auto-beta-router`) | |
| `user`, `service_tier` | configured | account-level identity, default tier |
| `usage`, `stream_options`, `transforms` | never (deprecated no-ops). Usage is always returned | |

The headers are `Authorization: Bearer …`, and `x-anthropic-beta: structured-outputs-2025-11-13`
when a Claude tool is `strict` (OpenRouter strips `strict` otherwise) and
`interleaved-thinking-2025-05-14` for `interleaved_thinking: Some(true)` on Claude.

### Options

`OpenRouterOptions` holds routing options. Client defaults
(`OpenRouterClient::with_default_options`) and per-request options
(`GenerationConfig::with_openrouter_options`) are merged field by field, the request
winning (also inside `provider` and `auto_router`). All options serialize, so they can
live in saved agent configs.

- `provider` (`ProviderPreferences`) takes every documented field (`order`, `only`, `ignore`,
  `allow_fallbacks`, `require_parameters`, `data_collection`, `zdr`,
  `enforce_distillable_text`, `quantizations`, `sort` as a strategy or `{by, partition}`,
  `max_price`, `preferred_min_throughput`, `preferred_max_latency`, per-provider
  `options`). `ProviderPreferences::pinned("anthropic")` sends `only` plus
  `allow_fallbacks: false` (`order` would disable sticky routing and the prompt cache that
  comes with it). `ProviderPreferences::zdr_only()` restricts routing to Zero Data
  Retention endpoints (then Claude runs only on Bedrock or Vertex, and OpenAI models mostly
  on Azure).
- `fallback_models` (`models`) is off by default. With it OpenRouter tries the next model on
  any error of the previous one, including moderation and refusal errors raised before any
  output, so a refused prompt may be answered by another model.
- `auto_router` (`AutoRouterOptions`) holds `allowed_models`, `excluded_models` and `cost_tier`,
  plus `provider` overrides, applied only when the model is `openrouter/auto` or
  `openrouter/auto-beta` and ignored otherwise, so they can be set once on the client.
  `AutoRouterOptions::zdr()` keeps router requests on ZDR endpoints with data collection
  denied. How far the router's own task classifier honours ZDR is not documented. For a
  hard guarantee use a dedicated API key with a ZDR guardrail on OpenRouter.
- `auto_exacto` takes an `AutoExactoPolicy`. Auto Exacto reorders providers by tool-calling quality
  on every request with tools, overriding sticky routing, so agent loops can miss their
  prompt cache. The default, `CacheAware`, sends `provider.sort: "price"` (which turns Auto
  Exacto off) on tool requests with caching enabled when the model bills cache writes
  (catalog `input_cache_write` above zero, or without a catalog an `anthropic/` or
  `openai/` model), and leaves OpenRouter's routing alone otherwise. `AllowAutoExacto` never
  adds a sort. `DisableAutoExacto` always does on tool requests. An explicit `sort` or
  `order`, or a sorting variant (`:exacto`, `:nitro`, `:floor`), always wins.
- `user` (per-end-user identifier for abuse isolation) and `service_tier`.

App attribution (`HTTP-Referer`, `X-OpenRouter-Title`, `X-OpenRouter-Categories`,
`X-OpenRouter-App-Visibility`) is sent only with
`OpenRouterClient::with_app_attribution(AppAttribution::new(url)...)`, for binaries that
want their own app credited.

### Reasoning

OpenRouter models take only `ReasoningConfig::OpenRouter(OpenRouterReasoning)`, with `effort`
(`none` to `max`, clamped by OpenRouter to the nearest level the model supports) or
`max_tokens` (not both), `exclude`, `enabled`, `summary`, `context` and `mode`. Other
variants are dropped with a warning, and nothing is converted implicitly.
`ReasoningConfig::to_openrouter()` converts them explicitly (OpenAI effort and summaries,
Anthropic budgets or adaptive effort, Gemini budgets and levels) and fails where there is
no equivalent. On Claude, a reasoning `max_tokens` budget must stay
below the request's `max_tokens`. This is checked before sending. `exclude: true` hides
the reasoning text (it is still billed). Whether it also withholds the `reasoning_details`
needed to continue tool calls is undocumented, so avoid it in tool loops.

Responses keep `message.reasoning_details` verbatim as
`ReasoningArtifact::OpenRouter { details }`, and every assistant turn sends them back
unmodified and in order, because Claude signatures and Gemini thought signatures must match
for tool calls to continue. Streamed detail chunks are merged by `index` (`text`, `summary` and
`data` concatenated, other non-null fields such as `signature` taken). Reasoning artifacts
from other providers are dropped with a debug log. `StreamEvent::ReasoningChunk` carries
`delta.reasoning`, or the text of `reasoning.text` / `reasoning.summary` items. Encrypted
items are never shown. A streamed `[REDACTED]` placeholder is never spliced into encrypted
data that arrives in other chunks.

`Model::supports_forced_tool_choice` applies Anthropic's rules to `anthropic/` slugs (and to
a catalog alias's target), so there's no forced tool on Claude Fable and Mythos 5.1 and 5.2, Opus 5.5 and
Sonnet 5.5, nor with a manual thinking budget, which OpenRouter reasoning means on Claude
models without adaptive thinking or with a reasoning `max_tokens` on models that take
budgets.

### Mid-conversation effort updates

`Conversation::add_reasoning_effort_update(ReasoningEffort::Low)` changes the effort from
that point on without touching earlier turns, so the prompt cache for them stays valid.
Call it just before the user turn it applies to and keep it in history. It is sent as a
content-less system message carrying `configuration_update` (OpenRouter's Chat
Completions form). A second call before another message replaces the pending update, since
adjacent updates are rejected. An update between an assistant's tool calls and their
results is rejected before sending (it would split the pair), and updates can't be combined
with pro reasoning or OpenAI `-pro` models. Support is per model. OpenRouter names Claude
Fable 5.1 and OpenAI GPT-6 Astra as the first models to accept updates and Claude Opus 5
as accepting them too, enables more as providers roll it out, and answers 400 for a model
without support. Claude rejects an update to `none` (`minimal` is sent as `low`), so arko
rejects one for `anthropic/` models before sending. The other providers reject a
conversation containing an update with `Error::UnsupportedFeature`.

### Responses and streams

| `finish_reason` | `StopReason` |
| --- | --- |
| `stop` | `EndTurn` (`ToolUse` with tool calls, `StopSequence` for a native `stop_sequence`) |
| `tool_calls` | `ToolUse` |
| `length` | `MaxTokens`. The first tool call whose arguments were cut off is dropped with every call after it |
| `content_filter` | `Refusal`, with `SafetyClassifier` when `native_finish_reason` is `refusal` (Anthropic's classifier), `Model` when `message.refusal` is set, and otherwise `ContentFilter` |
| `error` | an error (see below) |
| anything else | `Other` with the raw value |

A `message.refusal` with any other finish reason is a `Model` refusal. Refusal text is never
message text or a `TextChunk`. The raw `finish_reason` is `ModelCallUsage::stop_reason` and
`native_finish_reason` is in `stop_details`. `ModelCallUsage::model` is the model that
served the call, named by its dated permaslug. When it differs from the requested one
(fallbacks, routers, `~…-latest` aliases) `requested_model` is set, and `upstream_provider`
records OpenRouter's `provider` field when present. Permaslugs can reorder the name
(`anthropic/claude-4.5-sonnet-20250929` for `anthropic/claude-sonnet-4.5`), so without catalog
metadata only recognizable changes count (routers, `~` aliases and presets, configured
fallbacks, or another vendor). With it, the served model is compared with the catalog's
canonical slug. Variant suffixes and trailing dates never count.

Streams skip `: OPENROUTER PROCESSING` keep-alives, assemble tool calls by `index` (a new
id at an index already in use starts another call), and treat the final usage chunk, which
repeats the finish reason, as accounting rather than a second end. `ToolCallStart` and
`ToolCallArgumentsDelta` carry the call's 0-based position in the final
`message.tool_calls` (calls in the order they first appear), not OpenRouter's raw index. A
token limit keeps only the calls before the first cut-off one, so every kept call keeps
its announced position. A dropped call may have had a `ToolCallStart`. `End` follows a
finish reason once `[DONE]` or the usage chunk arrives. A stream that stops earlier yields
`Error::StreamTruncated`.

### Usage and cost

`input_tokens` is `prompt_tokens` (the total, including cache reads and writes),
`output_tokens` is `completion_tokens` (including reasoning), with `cached_tokens`,
`cache_write_tokens` and `reasoning_tokens` from the token details. The reported
`usage.cost` is the charge (`BillingKind::ProviderReported`). With bring-your-own-key
routing it is only OpenRouter's fee. The provider's own charge
(`cost_details.upstream_inference_cost`) is recorded as `UsageInfo::upstream_cost`, and
both are billed. Prices are used for an estimate only when no cost is reported.

### Errors

Error bodies are classified by `error.metadata.error_type` first, then by status (the
numeric `error.code` stands in for the status on errors that arrive after a 200, in a
stream chunk, as a 200 body with `error` instead of choices, or in `choices[0].error`).

- `refusal` (a provider refusing as an error, such as GPT-6 `bio_policy`/`cyber_policy`
  blocks) is `Error::Refusal` with `SafetyClassifier`. `content_policy_violation` and
  moderation flags (`metadata.reasons`, `flagged_input`) are `ContentFilter`. Never retried.
- 402 is retryable only for the in-flight spending budget
  (`limit_source: openrouter_in_flight_budget`) with a `Retry-After`. Exhausted credits or
  key limits are permanent.
- "No available model provider meets your routing requirements" and "No allowed
  providers" (503, sometimes 404) are a permanent configuration error
  (`code: no_eligible_provider`), unless a 503 carries a retry hint (`Retry-After` or a
  delay in the body). OpenRouter sends `Retry-After` "when every attempted provider
  returned a retry hint", so the error is then transient and keeps the delay.
- Rate limits, `provider_overloaded` (capacity), `provider_unavailable`, `timeout` and
  `server` are retryable. `Retry-After` is kept.

### Other generation settings

`openai_reasoning_mode`, `anthropic_thinking_enabled`, `openai_service_tier`,
`anthropic_fast_mode` and `anthropic_inference_geo` have no OpenRouter equivalent sent by
arko, so they are dropped with a warning (logged once per setting). Use `OpenRouterReasoning`
and `OpenRouterOptions` instead. On Claude models, `anthropic_cache_ttl` and
`interleaved_thinking: Some(true)` are sent (see [What is sent](#what-is-sent)),
`interleaved_thinking: Some(false)` is an error because OpenRouter can't turn it off, and
`anthropic_summarized_thinking` and `long_context` are accepted as no-ops, because
OpenRouter already returns summarized Claude thinking and enables extended context where the model
has it. On other models these four Claude settings are dropped with a warning too.

### Known gaps

- The provider uses Chat Completions only, so features of the Responses and Messages APIs
  are unavailable. Those are Anthropic's `stop_details` category and explanation, other
  Claude Messages-only features, and OpenAI's `phase` for GPT-5.x (dropping it can degrade
  multi-turn quality on GPT-5.3-codex to GPT-5.5, so use the OpenAI provider for those). OpenRouter strips OpenAI
  async tools on this API.
- Server tools, `response_format`, stop sequences, logprobs, `n > 1`, the debug echo and
  `GET /generation` statistics aren't exposed.
- `provider.max_price` is sent as JSON numbers, as in OpenRouter's routing guide (the
  OpenAPI schema says strings).
- Reasoning returned only as plain `message.reasoning` text, without `reasoning_details`,
  is streamed but not stored, so it isn't replayed on later turns.
- `parallel_tool_calls` is passed through (`Model::supports_disabling_parallel_tool_calls`
  is true) although the catalog lists it for few models. The live suite checks that it
  reaches Claude, GPT and Gemini. Which `error_type` accompanies the "routing
  requirements" 503 is undocumented, and if OpenRouter tags it as an outage it stays
  retryable.
- An opt-in live suite covers behaviour OpenRouter's documentation leaves open, such as
  `reasoning_details` round trips and tool continuation, cache hits with `session_id`, the
  Auto Router with ZDR, and effort updates:

  ```bash
  OPENROUTER_API_KEY=... cargo test -p arko_ai openrouter::live_tests -- --ignored --nocapture --test-threads=1
  ```

## Claude Code

`arko_ai::claude_code` drives the user's installed Claude Code CLI over its stream-json
control protocol, the protocol Anthropic's Python and TypeScript Agent SDKs use. There is
no official Rust Agent SDK. This module speaks the protocol directly, so it needs neither
Node nor Python. It is the transport of `Provider::ClaudeCode` models. Claude Code runs
its own agent loop, so these models take no `LLMClient` requests (`LLMClient` returns
`Error::ModelNotSupported`). arko_agents runs an agent whose model is one of them in a
Claude Code session (see [Claude Code models](arko_agents-guide.md#claude-code-models) in
the arko_agents guide).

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
| Turns | One process per conversation. `send` starts a turn, `receive_turn` collects it up to its `Result`. A message sent during a turn doesn't wait for its end. The CLI gives it to the model at the next tool boundary, in a system message after the tool result, and the turn doesn't split. `send_human` marks the text as the user's own (`origin` `human`), and the CLI then gives it as a text block after the tool result, in the same user message. The CLI reports what became of each message sent, by its UUID, in `command_lifecycle` messages (`Message::Other`). It says `started` once it takes the message into the conversation, just before its next request to the model, then `completed` when that turn ends, or `cancelled` when the message never reached a turn or that turn stopped. A message cancelled after `started` stays in the conversation |
| Model and effort | `--model` and `--effort` per process. `set_model` switches the model mid-session. To change effort, start a new session with `SessionStart::Resume` |
| System prompt | `system_prompt` (`--system-prompt` or `--append-system-prompt`). Claude Code records a conversation's prompt at its first request and sends that record on every later request and resume, until a compaction. `system_prompt_snapshot: Some(false)` (`--system-prompt-snapshot off`) sends the prompt the launch passes instead, for a resumed conversation whose prompt changed. Each later launch needs it too |
| Conversation history | Claude Code keeps the transcript. Hold on to `session_id()` and resume with `SessionStart::Resume { session, fork, at }`, where `at` goes on from an earlier message (the UUID `send` returns, or a message's `uuid`). `SessionStart::WithId` names a new session, and `SessionStart::Fork { session, at, new_session }` copies one (up to `at`) into a new session with the ID `new_session`, leaving the original as it was |
| Approvals | `permission_handler` answers the CLI's `can_use_tool` requests (`--permission-prompt-tool stdio`) |
| Hooks | `hooks` registers host callbacks for events such as `PreToolUse`. `Hook::deny_tool` blocks a call |
| Host tools | `tool_servers` are served in-process as MCP servers over the same pipes. The model sees `mcp__<server>__<tool>`. A `ClaudeTool` whose `read_only` returns `true` is listed with `readOnlyHint`, and Claude Code runs a response's calls to such tools together |
| Settings | `settings` (`--settings`, for example `{"autoCompactEnabled": false}` or `{"promptCacheTtl": "1h"}`). Unset, Claude Code caches the main conversation for 1 hour on a subscription within its limits and 5 minutes on an API key, and reports each request's split in `usage.cache_creation`. `setting_sources` (`--setting-sources`) picks the user's settings files, and `Some(vec![])` loads none |
| Control | `interrupt`, `set_model`, `set_permission_mode`, `request_usage` (asks for the plan's usage data and returns the channel its answer comes on) |
| Messages | `Message` variants keep their raw JSON, so message types this client does not model are still available. Usage follows Anthropic's exclusive counts, where `input_tokens`, `cache_read_input_tokens` and `cache_creation_input_tokens` add up to a request's whole input. An `assistant` message's output count is the one when its stream started (one response can arrive as several messages with the same id), and the turn's `result` sums the turn's requests. With `include_partial_messages`, each request's `message_delta` stream event has its final usage |

On Windows, npm installs Claude Code as a `claude.cmd` launcher script, which can't be
run without a shell. The client follows it to the package's `bin/claude.exe`, or to
`cli.js` run with `node` for older releases, as T3 Code does. Native installs are used as
found. A program running inside a Claude Code session inherits variables that describe
that session (`CLAUDE_CODE_SESSION_ID`, its messaging socket, its effort). The client
removes them, so the CLI it starts runs as its own session. It also removes variables such
a session's environment sets that change how the CLI behaves (`CLAUDE_AUTO_BACKGROUND_TASKS`
runs subagents in the background, `CLAUDE_CODE_BG_TASKS_REPORT_RUNNING`,
`CLAUDE_AUTOCOMPACT_PCT_OVERRIDE`, `CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD`,
`CLAUDE_CODE_USER_EMAIL`), unless `ClaudeOptions::env` sets them. Unless `ClaudeOptions::env`
sets it, the client also sets `CLAUDE_BASH_MAINTAIN_PROJECT_WORKING_DIR=1`, so each `Bash`
call starts in the session's working directory (by default the CLI keeps a `cd` from one
call to the next), as a host that checks each call's command from there expects. It also
sets `DISABLE_AUTOUPDATER=1` unless `ClaudeOptions::env` sets it (`NO_SELF_UPDATE`), so the
CLI never updates itself. An update swaps the installed binary under the host's running
sessions, and the user's own setting for it isn't read when the user's settings files are
left out.

The CLI runs in a process group of its own (on Windows, a job object that kills its
processes when closed), with the programs it starts. `close`, or dropping the session,
kills a command a Bash call left running as well as the CLI. `process_tree::ProcessTree`
does the same for any command. `ProcessTree::spawn(&mut command)` returns the child and a
tree, and `kill` or dropping the tree ends both. Kill the tree before collecting the child's
exit status, as `ProcessTree::wait(&mut child)` does. On Unix the group's ID is the child's
process ID, which another program can take once the child is collected.
`process_tree::exited(&mut child)` waits for a child to exit without collecting it.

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

`--reasoning` reasons at the model's defaults, sending no effort or level. On OpenAI that
means the model's default effort (none on GPT-5.1, 5.2 and 5.4, which then don't reason)
and no reasoning summaries. Pass `--reasoning-level` for an effort and summaries. Claude
models that need a manual thinking budget get half of `--max-tokens` (or of the model's
output limit), between 1,024 and 16,000 tokens. `--reasoning-level` and
`--reasoning-effort` set the effort, level or budget explicitly.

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
