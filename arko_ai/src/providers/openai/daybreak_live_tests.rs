//! Opt-in live checks of Daybreak over the Codex login (`$CODEX_HOME/auth.json`
//! or `~/.codex/auth.json`). The first reads the login's model catalog. The
//! second sends two one-line requests, with Daybreak off and on, and prints
//! the program each named and the status it got. Nothing about the
//! credentials is printed, and `OPENAI_LIVE_TRACE` keeps the requests'
//! bodies.
//!
//! ```text
//! cargo test -p arko_ai daybreak::live_tests -- --ignored --nocapture --test-threads=1
//! ```

use super::*;
use crate::{
    codex_auth::CodexAuthFile,
    config::GenerationConfig,
    conversation::Conversation,
    model::Model,
    providers::{ProviderClient, StreamEvent},
    trace::RequestTrace,
};
use futures::StreamExt;
use serde_json::json;

/// The Codex login's client, tracing to `OPENAI_LIVE_TRACE` when it's set
/// (the requests and responses, with credentials redacted).
fn live_client() -> Option<OpenAIClient> {
    match CodexAuthFile::load_default() {
        Ok(file) => {
            let client = file.openai_client().expect("ChatGPT credentials");
            let trace = std::env::var("OPENAI_LIVE_TRACE")
                .ok()
                .map(RequestTrace::new);
            Some(client.with_request_trace(trace))
        }
        Err(error) => {
            eprintln!("skipping: no Codex login ({error})");
            None
        }
    }
}

/// Prints each model of the login's catalog with the programs it lists, or
/// that it lists none.
#[tokio::test]
#[ignore = "live ChatGPT catalog request, needs a Codex login"]
async fn the_catalog_says_which_programs_each_model_offers() {
    let Some(client) = live_client() else {
        return;
    };
    let auth = client.snapshot_auth().await;
    let (body, etag) = client.fetch_catalog_body(&auth).await.unwrap();
    println!(
        "{}",
        json!({"client_version": CODEX_CATALOG_VERSION, "etag": etag.is_some(),
            "models": body["models"].as_array().map_or(0, Vec::len)})
    );
    for model in body["models"].as_array().into_iter().flatten() {
        println!(
            "{}",
            json!({"slug": model["slug"],
                "available_access_programs": model.get("available_access_programs")})
        );
    }
}

/// Sends "Reply with OK." with Daybreak off on `OPENAI_LIVE_OFF_MODEL`
/// (GPT-6.2 Sol by default) and on with `OPENAI_LIVE_ON_MODEL` (the same),
/// and prints each request's program and result.
#[tokio::test]
#[ignore = "live ChatGPT requests on the plan's quota, needs a Codex login"]
async fn short_requests_name_the_program() {
    let Some(client) = live_client() else {
        return;
    };
    let pick = |name: &str| std::env::var(name).unwrap_or_else(|_| "gpt-6.2-sol".into());
    for (model, enabled) in [
        (pick("OPENAI_LIVE_OFF_MODEL"), false),
        (pick("OPENAI_LIVE_ON_MODEL"), true),
    ] {
        let daybreak = Daybreak::new(enabled);
        let model = Model::get(crate::model::Provider::OpenAI, &model).expect("a registered model");
        let auth = client.snapshot_auth().await;
        let request = client.build_request(
            &Conversation::new(model.clone()),
            &GenerationConfig::default(),
            true,
        );
        let program = client
            .access_programs(&daybreak, &auth, &model.id, &request.unwrap().model)
            .await
            .map(|program| serde_json::to_value(program).unwrap());
        let mut conversation = Conversation::new(model.clone());
        conversation.add_user_message("Reply with OK.");
        let config = GenerationConfig::default().with_openai_daybreak(daybreak);
        let outcome = match client.generate_stream(&conversation, &config).await {
            Ok(mut stream) => {
                let mut text = String::new();
                let mut outcome = Ok(());
                while let Some(event) = stream.next().await {
                    match event {
                        Ok(StreamEvent::End(response)) => text = response.text(),
                        Ok(_) => {}
                        Err(error) => outcome = Err(error.to_string()),
                    }
                }
                outcome.map(|()| text)
            }
            Err(error) => Err(error.to_string()),
        };
        println!(
            "{}",
            json!({"model": model.id, "daybreak": enabled,
                "access_programs": program.as_ref().ok(), "refused_before_sending": program.as_ref().err().map(ToString::to_string),
                "reply": outcome.as_ref().ok(), "error": outcome.as_ref().err()})
        );
    }
}
