# arko_ai

arko_ai is a Rust client for OpenAI, Anthropic, Google Gemini, and OpenRouter. It also runs
Claude models through an installed Claude Code CLI and supports Voyage text embeddings.

One `LLMClient` routes each `Conversation` to the provider for the selected model. Every
provider returns the same response type. It includes text and reasoning, tool calls, stop
reasons and refusals, token usage, and cost.

- OpenAI with an API key, a ChatGPT sign-in (OAuth, also from a Codex `auth.json`), or
  [both](../docs/arko_ai-guide.md#openai-routes). Each model can choose its route.
- Streaming, native tool calls, images in user messages and tool results, and reasoning
  settings for each provider
- Prompt caching by default and replay of each provider's reasoning on later turns
- A registry of model prices and context limits, plus cost per call
- Retry hints and error kinds including rate limits, capacity, authentication, and context
  overflow
- Claude Code as a provider with in-process tools, hooks, and resumable sessions
- Antigravity as a provider with a private profile and access to the host's tools over MCP
- Local token counts for Voyage embeddings

## Install

```toml
[dependencies]
arko_ai = "0.7"
tokio = { version = "1", features = ["full"] }
futures = "0.3"    # for consuming response streams
```

Use Rust 1.89 or later. You'll need a C compiler for AWS-LC (through rustls) and for ring
and Oniguruma (through tokenizers).

## Example

```rust
use arko_ai::{GenerationConfig, LLMClient, Model, StreamEvent};
use futures::StreamExt;

#[tokio::main]
async fn main() -> Result<(), arko_ai::Error> {
    // Configures every provider whose credentials are in the environment.
    let client = LLMClient::from_env()?;
    let mut conversation = client
        .new_conversation(Model::anthropic_claude_opus_5_5())
        .with_system_message("Answer in one short paragraph.");
    conversation.add_user_message("What does a borrow checker do?");

    let config = GenerationConfig::default().with_max_tokens(2048);
    let response = client.generate_text(&conversation, config.clone()).await?;
    println!("{}", response.text());
    println!("Billed: ${:.6}", response.usage.billed());
    conversation.add_assistant_message_from_response(response);

    // Stream the next reply in the same conversation.
    conversation.add_user_message("And what is a lifetime?");
    let mut stream = client.generate_stream(&conversation, config.clone()).await?;
    while let Some(event) = stream.next().await {
        match event? {
            StreamEvent::TextChunk(text) => print!("{text}"),
            StreamEvent::End(response) => {
                conversation.add_assistant_message_from_response(*response);
            }
            _ => {}
        }
    }
    Ok(())
}
```

Set `ANTHROPIC_API_KEY` for this example. See
[Providers and credentials](../docs/arko_ai-guide.md#providers-and-credentials) for each
provider's environment variables and the builder methods that take credentials directly.

The `llm_client_cli` example is a command-line chat with any configured provider:

```bash
cargo run -p arko_ai --example llm_client_cli -- models
```

## Documentation

- The [arko_ai guide](../docs/arko_ai-guide.md) covers providers and credentials, models,
  generation settings and tool calls, images, stop reasons and refusals, ChatGPT OAuth, usage
  and cost, errors and retries, Voyage embeddings, OpenRouter, and Claude Code.
- The [reference map](../docs/reference-map.md#arko_ai) lists every public type with its
  defaults and the file that defines it.

## License

Licensed under either of [Apache License, Version 2.0](../LICENSE-APACHE) or
[MIT license](../LICENSE-MIT), at your option.
