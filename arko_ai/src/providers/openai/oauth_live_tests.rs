//! An opt-in live test of the ChatGPT backend over the Codex login
//! (`$CODEX_HOME/auth.json` or `~/.codex/auth.json`). It uses the plan's
//! quota, one request of about 300,000 input tokens by default.
//!
//! ```text
//! cargo test -p arko_ai openai::oauth_live_tests -- --ignored --nocapture --test-threads=1
//! ```
//!
//! `OPENAI_LIVE_MODEL` picks the model (GPT-6 Astra by default),
//! `OPENAI_LIVE_INPUT_TOKENS` the request's size, and `OPENAI_LIVE_TRACE` a
//! folder for its trace (prompts and responses, with credentials redacted).

use super::*;
use crate::{
    codex_auth::CodexAuthFile,
    model::{Model, Provider},
    reasoning::{OpenAIEffort, ReasoningConfig},
};
use serde_json::json;

/// About `tokens` tokens of numbered notes that no other run shares, at
/// about 17.5 tokens a note.
fn long_text(nonce: &str, tokens: usize) -> String {
    const WORDS: [&str; 16] = [
        "amber", "falcon", "crosses", "seven", "quiet", "rivers", "before", "dawn", "copper",
        "lantern", "gathers", "distant", "harbor", "winds", "under", "slate",
    ];
    let mut state: u32 = 0x9e37_79b9;
    let mut text = format!("Reference notes {nonce}.\n");
    for line in 0..tokens * 2 / 35 {
        text.push_str(&format!("Note {line:05}:"));
        for _ in 0..11 {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            text.push(' ');
            text.push_str(WORDS[(state % 16) as usize]);
        }
        text.push_str(".\n");
    }
    text
}

/// The backend takes a request past the default context window of the
/// model's Codex catalog entry (272,000 tokens for most models), since the
/// window is the client's, and the model reads the start of it. On a model
/// whose default is larger, `OPENAI_LIVE_INPUT_TOKENS` must pass it.
#[tokio::test]
#[ignore = "live ChatGPT request on the plan's quota, needs a Codex login"]
async fn the_backend_takes_input_past_the_default_window() {
    let client = match CodexAuthFile::load_default() {
        Ok(file) => file.openai_client().expect("ChatGPT credentials"),
        Err(error) => {
            eprintln!("skipping: no Codex login ({error})");
            return;
        }
    };
    let tokens = std::env::var("OPENAI_LIVE_INPUT_TOKENS")
        .ok()
        .and_then(|tokens| tokens.parse().ok())
        .unwrap_or(300_000);
    let id = std::env::var("OPENAI_LIVE_MODEL").unwrap_or_else(|_| "gpt-6-astra".into());
    let model = Model::get(Provider::OpenAI, &id).expect("a registered OpenAI model");
    let client = match std::env::var("OPENAI_LIVE_TRACE") {
        Ok(dir) => client.with_request_trace(Some(RequestTrace::new(dir))),
        Err(_) => client,
    };
    let notes = long_text(&uuid::Uuid::new_v4().to_string(), tokens);
    let first_word = notes
        .lines()
        .find_map(|line| line.strip_prefix("Note 00007: "))
        .and_then(|rest| rest.split(' ').next())
        .unwrap()
        .to_string();
    let mut conversation =
        Conversation::new(model.clone()).with_system_message("Answer in one word.");
    conversation.add_user_message(&format!(
        "{notes}\nWhat is the first word of note 00007? Reply with that word only."
    ));
    let config = GenerationConfig::default()
        .with_reasoning(ReasoningConfig::openai(OpenAIEffort::Low, false));
    let response = client
        .generate_text(&conversation, &config)
        .await
        .unwrap_or_else(|error| panic!("refused: {error:?}"));
    let reply: String = response
        .message
        .content
        .iter()
        .filter_map(|content| content.as_text())
        .collect();
    println!(
        "{}",
        json!({
            "model": model.id,
            "input_tokens": response.usage.input_tokens,
            "output_tokens": response.usage.output_tokens,
            "reply": reply,
            "expected": first_word,
        })
    );
    let default = crate::input_limit::chatgpt_oauth_window(&model.id).default;
    assert!(
        response.usage.input_tokens > default,
        "{} input tokens, {default} by default",
        response.usage.input_tokens
    );
    assert!(reply.contains(&first_word), "{reply}");
}
