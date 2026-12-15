//! How much input a model accepts on the auth path in use.
use std::collections::BTreeMap;
use std::sync::{Arc, PoisonError, RwLock};

use crate::model::{Model, Provider};
use crate::providers::openai::OpenAIClient;

/// The input limit, in tokens, of the ChatGPT OAuth (Codex) backend for most
/// models by default, and for every model Codex's catalog lacks (see
/// [`chatgpt_oauth_window`]). It is the `context_window` of most GPT-5.x and
/// GPT-6 entries in that catalog. OpenAI does not document it. The window is
/// the client's, since requests carry none, and [`ChatGptWindows`] raises
/// it. GPT-6 Astra took a request of 431,529 input tokens over ChatGPT OAuth.
/// The API accepts 922,000 input tokens for GPT-5.6 and GPT-6.
pub const CHATGPT_OAUTH_MAX_INPUT_TOKENS: usize = 272_000;

/// The default ChatGPT OAuth input limit of the models whose Codex catalog
/// entry has a `context_window` of 500,000, which are GPT-6.2 Sol, GPT-6.1
/// Sol, and GPT-6.1 Terra. OpenAI's Codex docs give the same default context
/// for GPT-6.2 Sol and GPT-6.1 Sol.
pub const CHATGPT_OAUTH_LONG_MAX_INPUT_TOKENS: usize = 500_000;

/// The Codex release whose model catalog the ChatGPT login reads, rust-v0.177.1
/// (openai/codex 68bee04c). Daybreak's catalog request sends it as
/// `client_version`, and the backend lists only the models a client of this
/// version handles. `CHATGPT_WINDOWS` comes from the models.json bundled
/// with the same release, and the two are refreshed together. Its GPT-6.3
/// Astra row comes from a later commit.
pub(crate) const CODEX_CATALOG_VERSION: &str = "0.177.1";

/// Each model's context window on the ChatGPT login, as `(id,
/// context_window, max_context_window)` from Codex's bundled model catalog
/// (`codex-rs/models-manager/models.json` at rust-v0.177.1, openai/codex
/// 68bee04c), for the models in this crate's registry. GPT-6.3 Astra, whose
/// entry asks for Codex 0.177.0 or later, joined the catalog after that
/// release (openai/codex 219674a3). It is refreshed with
/// [`CODEX_CATALOG_VERSION`]. Codex uses `context_window` unless its
/// `model_context_window` setting asks for more, which it holds to
/// `max_context_window` (`with_config_overrides` in
/// `codex-rs/models-manager/src/model_info.rs`). Requests carry no window,
/// so the window only decides when the client compacts or hands over.
const CHATGPT_WINDOWS: &[(&str, usize, usize)] = &[
    ("gpt-6.3-astra", 272_000, 872_000),
    ("gpt-6.2-sol", 500_000, 872_000),
    ("gpt-6.2-astra", 272_000, 872_000),
    ("gpt-6-astra", 272_000, 872_000),
    ("gpt-6.1-sol", 500_000, 872_000),
    ("gpt-6.1-terra", 500_000, 872_000),
    ("gpt-6-sol", 272_000, 872_000),
    ("gpt-6-luna", 272_000, 872_000),
    ("gpt-5.6-sol", 272_000, 872_000),
    ("gpt-5.6-terra", 272_000, 872_000),
    ("gpt-5.6-luna", 272_000, 872_000),
    ("gpt-5.5", 272_000, 272_000),
];

/// A model's context window on the ChatGPT login, in tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChatGptWindow {
    /// The window it has unless a setting raises it.
    pub default: usize,
    /// The most a setting can raise it to.
    pub max: usize,
}

/// The context window of the OpenAI model `id` on the ChatGPT login, from
/// Codex's model catalog. A dated snapshot ID has its model's window, as the
/// backend is sent the model without the date. A model the catalog lacks
/// has [`CHATGPT_OAUTH_MAX_INPUT_TOKENS`], which can't be raised.
pub fn chatgpt_oauth_window(id: &str) -> ChatGptWindow {
    let id = OpenAIClient::request_model_id(id, true);
    CHATGPT_WINDOWS
        .iter()
        .find(|(listed, _, _)| *listed == id)
        .map_or(
            ChatGptWindow {
                default: CHATGPT_OAUTH_MAX_INPUT_TOKENS,
                max: CHATGPT_OAUTH_MAX_INPUT_TOKENS,
            },
            |&(_, default, max)| ChatGptWindow { default, max },
        )
}

/// The default input limit of the ChatGPT OAuth backend for the OpenAI model
/// `id`, [`CHATGPT_OAUTH_LONG_MAX_INPUT_TOKENS`] for GPT-6.2 Sol, GPT-6.1 Sol,
/// and GPT-6.1 Terra, else [`CHATGPT_OAUTH_MAX_INPUT_TOKENS`]. See
/// [`chatgpt_oauth_window`].
pub fn chatgpt_oauth_max_input_tokens(id: &str) -> usize {
    chatgpt_oauth_window(id).default
}

/// The most input tokens `model` accepts on the given auth path, with every
/// window at its default. Returns [`Model::max_input_tokens`], capped at
/// [`chatgpt_oauth_max_input_tokens`] for OpenAI models when
/// `openai_chatgpt_oauth` is set. `None` when the model's limit is unknown
/// (`max_input_tokens` of 0, as for [`Model::openrouter`] models built
/// without the catalog).
///
/// [`ChatGptWindows::effective_max_input_tokens`] takes raised windows into
/// account, and
/// [`LLMClient::max_input_tokens`](crate::client::LLMClient::max_input_tokens)
/// reads the auth path and the windows from the client.
pub fn effective_max_input_tokens(model: &Model, openai_chatgpt_oauth: bool) -> Option<usize> {
    limit_on(model, openai_chatgpt_oauth, chatgpt_oauth_max_input_tokens)
}

fn limit_on(
    model: &Model,
    openai_chatgpt_oauth: bool,
    chatgpt_window: impl FnOnce(&str) -> usize,
) -> Option<usize> {
    match model.max_input_tokens {
        0 => None,
        limit if model.provider == Provider::OpenAI && openai_chatgpt_oauth => {
            Some(limit.min(chatgpt_window(&model.id)))
        }
        limit => Some(limit),
    }
}

/// Context windows raised on the ChatGPT login, by model ID, as Codex's
/// `model_context_window` raises one. Clones share the windows. A host sets
/// them on the handle its [`LLMClient`](crate::client::LLMClient) holds
/// ([`chatgpt_windows`](crate::client::LLMClient::chatgpt_windows)), and
/// every clone of that client, with the agent runs using it, goes by them
/// from its next request.
#[derive(Debug, Clone, Default)]
pub struct ChatGptWindows(Arc<RwLock<BTreeMap<String, usize>>>);

impl ChatGptWindows {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the window of the model `id` to `tokens`, or back to its default
    /// with `None`. A window over the model's [`max`](ChatGptWindow::max)
    /// is held to it, as Codex holds one.
    pub fn set(&self, id: &str, tokens: Option<usize>) {
        let mut windows = self.0.write().unwrap_or_else(PoisonError::into_inner);
        match tokens {
            Some(tokens) => windows.insert(id.to_string(), tokens),
            None => windows.remove(id),
        };
    }

    /// Replaces every window set with `windows`.
    pub fn replace(&self, windows: BTreeMap<String, usize>) {
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = windows;
    }

    /// The window set for the model `id`, as it was set.
    pub fn get(&self, id: &str) -> Option<usize> {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
            .copied()
    }

    /// Every window set, by model ID.
    pub fn all(&self) -> BTreeMap<String, usize> {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The context window of the model `id` on the ChatGPT login, meaning
    /// the one set, up to the model's most, else its default.
    pub fn window(&self, id: &str) -> usize {
        let window = chatgpt_oauth_window(id);
        self.get(id)
            .map_or(window.default, |tokens| tokens.min(window.max))
    }

    /// [`effective_max_input_tokens`], with these windows for OpenAI models
    /// on the ChatGPT login.
    pub fn effective_max_input_tokens(
        &self,
        model: &Model,
        openai_chatgpt_oauth: bool,
    ) -> Option<usize> {
        limit_on(model, openai_chatgpt_oauth, |id| self.window(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::LLMClient;

    #[test]
    fn chatgpt_oauth_caps_openai_models_only() {
        let luna = Model::openai_gpt_5_6_luna();
        assert_eq!(effective_max_input_tokens(&luna, false), Some(922_000));
        assert_eq!(effective_max_input_tokens(&luna, true), Some(272_000));
        let gpt_6 = Model::openai_gpt_6_luna();
        assert_eq!(effective_max_input_tokens(&gpt_6, true), Some(272_000));
        // A limit under the backend's stays as it is.
        let small = Model {
            max_input_tokens: 128_000,
            ..Model::openai_gpt_5_5()
        };
        assert_eq!(effective_max_input_tokens(&small, true), Some(128_000));
        // The flag is about OpenAI requests, and other providers keep theirs.
        let opus = Model::anthropic_claude_opus_5_5();
        assert_eq!(
            effective_max_input_tokens(&opus, true),
            Some(opus.max_input_tokens)
        );
        assert_eq!(
            effective_max_input_tokens(&Model::openrouter("openai/gpt-5.6-luna"), false),
            None
        );
    }

    /// Each OpenAI model's limit over ChatGPT OAuth follows the
    /// `context_window` of its Codex catalog entry
    /// (`codex-rs/models-manager/models.json` at rust-v0.177.1, and at
    /// openai/codex 219674a3 for GPT-6.3 Astra).
    #[test]
    fn chatgpt_oauth_limits_follow_codex_catalog_context_windows() {
        for (id, limit) in [
            ("gpt-6.3-astra", 272_000),
            ("gpt-6.2-sol", 500_000),
            ("gpt-6.1-sol", 500_000),
            ("gpt-6.1-terra", 500_000),
            ("gpt-6.2-astra", 272_000),
            ("gpt-6-astra", 272_000),
            ("gpt-6-sol", 272_000),
            ("gpt-6-luna", 272_000),
            ("gpt-5.6-sol", 272_000),
            ("gpt-5.5-2026-04-23", 272_000),
        ] {
            let model = Model::find(id).unwrap_or_else(|| panic!("{id}"));
            assert_eq!(
                effective_max_input_tokens(&model, true),
                Some(limit),
                "{id}"
            );
            assert_eq!(chatgpt_oauth_max_input_tokens(id), limit, "{id}");
            assert_eq!(
                effective_max_input_tokens(&model, false),
                Some(model.max_input_tokens),
                "{id}"
            );
        }
    }

    /// The most each window can be raised to is the `max_context_window` of
    /// its Codex catalog entry, and a model the catalog lacks keeps its
    /// default.
    #[test]
    fn chatgpt_windows_rise_to_the_codex_catalog_max() {
        for (id, default, max) in [
            ("gpt-6.3-astra", 272_000, 872_000),
            ("gpt-6.2-sol", 500_000, 872_000),
            ("gpt-6.2-astra", 272_000, 872_000),
            ("gpt-6-astra", 272_000, 872_000),
            ("gpt-6.1-terra", 500_000, 872_000),
            ("gpt-6-luna", 272_000, 872_000),
            ("gpt-5.6-luna", 272_000, 872_000),
            ("gpt-5.5-2026-04-23", 272_000, 272_000),
            ("gpt-5.4-2026-03-05", 272_000, 272_000),
            ("o3-2025-04-16", 272_000, 272_000),
        ] {
            assert_eq!(
                chatgpt_oauth_window(id),
                ChatGptWindow { default, max },
                "{id}"
            );
        }
        // A window that rises at all rises at most to what the API accepts.
        for model in crate::providers::openai::list_models() {
            let window = chatgpt_oauth_window(&model.id);
            assert!(window.default <= window.max, "{}", model.id);
            assert!(
                window.max == window.default || window.max <= model.max_input_tokens,
                "{}",
                model.id
            );
        }
    }

    #[test]
    fn a_raised_window_is_held_to_the_model_max_and_shared_by_clones() {
        let astra = Model::openai_gpt_6_astra();
        let windows = ChatGptWindows::new();
        let clone = windows.clone();
        assert_eq!(
            windows.effective_max_input_tokens(&astra, true),
            Some(272_000)
        );
        clone.set("gpt-6-astra", Some(600_000));
        assert_eq!(windows.get("gpt-6-astra"), Some(600_000));
        assert_eq!(
            windows.effective_max_input_tokens(&astra, true),
            Some(600_000)
        );
        // The API key's limit isn't the ChatGPT login's.
        assert_eq!(
            windows.effective_max_input_tokens(&astra, false),
            Some(922_000)
        );
        windows.set("gpt-6-astra", Some(2_000_000));
        assert_eq!(windows.window("gpt-6-astra"), 872_000);
        // A model whose window can't be raised keeps it.
        windows.set("gpt-5.5-2026-04-23", Some(600_000));
        assert_eq!(
            windows.effective_max_input_tokens(&Model::openai_gpt_5_5(), true),
            Some(272_000)
        );
        // Other providers' limits don't change.
        let opus = Model::anthropic_claude_opus_5_5();
        windows.set(&opus.id, Some(100_000));
        assert_eq!(
            windows.effective_max_input_tokens(&opus, true),
            Some(opus.max_input_tokens)
        );
        windows.set("gpt-6-astra", None);
        assert_eq!(clone.window("gpt-6-astra"), 272_000);
        windows.replace(BTreeMap::from([("gpt-6-luna".to_string(), 500_000)]));
        assert_eq!(
            clone.all(),
            BTreeMap::from([("gpt-6-luna".to_string(), 500_000)])
        );
    }

    /// The client's limit, which the agent runtime's overflow guard reads,
    /// follows the windows set on its handle, from any clone.
    #[tokio::test]
    async fn the_client_goes_by_its_raised_windows() {
        let astra = Model::openai_gpt_6_astra();
        let oauth =
            LLMClient::new().with_openai_chatgpt_oauth("access", Some("refresh"), "account");
        let clone = oauth.clone();
        oauth.chatgpt_windows().set("gpt-6-astra", Some(872_000));
        assert_eq!(clone.max_input_tokens(&astra).await, Some(872_000));
        let api_key = LLMClient::new().with_openai_api_key("key");
        api_key.chatgpt_windows().set("gpt-6-astra", Some(500_000));
        assert_eq!(api_key.max_input_tokens(&astra).await, Some(922_000));
        // A host's own handle, given before or after the OpenAI client.
        let windows = ChatGptWindows::new();
        let before = LLMClient::new()
            .with_chatgpt_windows(windows.clone())
            .with_openai_chatgpt_oauth("access", None, "account");
        let after = LLMClient::new()
            .with_openai_chatgpt_oauth("access", None, "account")
            .with_chatgpt_windows(windows.clone());
        windows.set("gpt-6-astra", Some(400_000));
        assert_eq!(before.max_input_tokens(&astra).await, Some(400_000));
        assert_eq!(after.max_input_tokens(&astra).await, Some(400_000));
    }

    #[tokio::test]
    async fn the_client_supplies_its_openai_auth_path() {
        let luna = Model::openai_gpt_5_6_luna();
        let api_key = LLMClient::new().with_openai_api_key("key");
        assert_eq!(api_key.max_input_tokens(&luna).await, Some(922_000));
        let oauth =
            LLMClient::new().with_openai_chatgpt_oauth("access", Some("refresh"), "account");
        assert_eq!(oauth.max_input_tokens(&luna).await, Some(272_000));
        let opus = Model::anthropic_claude_opus_5_5();
        assert_eq!(
            oauth.max_input_tokens(&opus).await,
            Some(opus.max_input_tokens)
        );
        // No OpenAI client configured, so the registry limit applies.
        assert_eq!(
            LLMClient::new().max_input_tokens(&luna).await,
            Some(922_000)
        );
    }
}
