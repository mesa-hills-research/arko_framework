//! Daybreak, OpenAI's broader access for authorized cybersecurity work, asked
//! for as Codex asks for it. A request on the ChatGPT login names a cyber
//! access program (`access_programs.cyber`) from those the login's Codex
//! model catalog lists for the model, Daybreak Blue (else Daybreak Red) when
//! Daybreak is on, and `standard` when it is off. A model that lists programs
//! but no Daybreak one is refused before its request is sent while Daybreak
//! is on, and a model the catalog says nothing of gets no program, so the
//! server's own default applies (`program_for_turn` in openai/codex
//! `codex-rs/tui/src/daybreak.rs`, `for_auth` in
//! `codex-rs/core/src/cyber_access_program.rs`).
//!
//! The catalog (`GET {base}/models?client_version=...`) lists what each
//! model offers this login. It is fetched the first time a request needs it,
//! kept for five minutes and fetched again sooner when a response's
//! `X-Models-Etag` says it changed, as Codex keeps it
//! (`codex-rs/models-manager/src/manager.rs`). A fetch that fails or takes
//! over five seconds leaves the programs unknown, and the last catalog that
//! worked is used until the next try.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use reqwest::header::{ACCEPT, ETAG};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{CODEX_BASE_URL, OpenAIAuth, OpenAIClient};
use crate::error::Error;

/// The Codex release whose model catalog is read, rust-v0.174.0 (openai/codex
/// 2d42293d). The catalog lists only the models a client of this version
/// handles. The ChatGPT context windows (`input_limit.rs`) come from the
/// models.json bundled with the same release, so the two are updated
/// together.
pub(crate) const CODEX_CATALOG_VERSION: &str = "0.174.0";

/// How long a catalog is used before it is fetched again (Codex's
/// `DEFAULT_MODEL_CACHE_TTL`).
const CATALOG_TTL: Duration = Duration::from_secs(300);

/// How long a catalog fetch may take (Codex's `MODELS_REFRESH_TIMEOUT`).
const CATALOG_TIMEOUT: Duration = Duration::from_secs(5);

/// The header of a response that names the catalog's current version.
const MODELS_ETAG_HEADER: &str = "x-models-etag";

/// A cyber access program, as the request and the catalog name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CyberProgram {
    Standard,
    DaybreakBlue,
    DaybreakRed,
}

/// The request's `access_programs` field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub(super) struct AccessPrograms {
    pub(super) cyber: CyberProgram,
}

/// What a request sends for Daybreak, by [`daybreak_choice`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DaybreakChoice {
    /// The program to name.
    Send(CyberProgram),
    /// No program, since Daybreak is off and the model doesn't list
    /// `standard`.
    Omit,
    /// No program, since the catalog says nothing of the model's programs.
    Unconfirmed,
    /// No request, since Daybreak is on and the model lists programs but no
    /// Daybreak one.
    Unavailable,
}

/// What a request of a model whose catalog entry lists `programs` (`None`
/// when the catalog says nothing of them) sends, with Daybreak on when
/// `enabled`, as Codex's `program_for_turn` decides.
pub fn daybreak_choice(programs: Option<&[CyberProgram]>, enabled: bool) -> DaybreakChoice {
    let Some(programs) = programs.filter(|programs| !programs.is_empty()) else {
        return DaybreakChoice::Unconfirmed;
    };
    if enabled {
        [CyberProgram::DaybreakBlue, CyberProgram::DaybreakRed]
            .into_iter()
            .find(|program| programs.contains(program))
            .map_or(DaybreakChoice::Unavailable, DaybreakChoice::Send)
    } else if programs.contains(&CyberProgram::Standard) {
        DaybreakChoice::Send(CyberProgram::Standard)
    } else {
        DaybreakChoice::Omit
    }
}

/// Whether Daybreak is on, with the catalogs of the ChatGPT logins that
/// asked, for every clone. A host keeps one for a session and installs it
/// with [`LLMClient::with_daybreak`](crate::LLMClient::with_daybreak), so
/// every request of the session's agents goes by it. Without one, no
/// program is named and no catalog is fetched.
#[derive(Clone, Default)]
pub struct Daybreak {
    inner: Arc<Inner>,
}

#[derive(Default)]
struct Inner {
    enabled: AtomicBool,
    /// The catalog of each ChatGPT account, by account ID.
    catalogs: Mutex<HashMap<String, Catalog>>,
    /// Held while a catalog is fetched, so requests made meanwhile wait for
    /// it rather than fetch it again.
    refresh: tokio::sync::Mutex<()>,
    /// The models whose programs couldn't be confirmed, each said once.
    unconfirmed: Mutex<HashSet<String>>,
    /// Where those models are said ([`Daybreak::unconfirmed`]).
    notices: Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>,
}

/// One account's catalog.
#[derive(Clone)]
struct Catalog {
    /// When it was fetched or last tried, or `None` when it must be
    /// fetched again before use.
    checked: Option<Instant>,
    /// The programs of each model the catalog lists them for. `None` while
    /// no fetch has worked.
    models: Option<Arc<HashMap<String, Vec<CyberProgram>>>>,
    /// The version the catalog names, from its `ETag`.
    etag: Option<String>,
}

impl Catalog {
    fn fresh(&self) -> bool {
        self.checked
            .is_some_and(|checked| checked.elapsed() < CATALOG_TTL)
    }

    fn programs(&self, model: &str) -> Option<Vec<CyberProgram>> {
        self.models.as_ref()?.get(model).cloned()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl std::fmt::Debug for Daybreak {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Daybreak")
            .field("enabled", &self.enabled())
            .finish_non_exhaustive()
    }
}

impl Daybreak {
    /// Daybreak on when `enabled`, with no catalog yet.
    pub fn new(enabled: bool) -> Self {
        let daybreak = Self::default();
        daybreak.set_enabled(enabled);
        daybreak
    }

    pub fn enabled(&self) -> bool {
        self.inner.enabled.load(Ordering::SeqCst)
    }

    /// Turns Daybreak on or off from the next request.
    pub fn set_enabled(&self, enabled: bool) {
        self.inner.enabled.store(enabled, Ordering::SeqCst);
    }

    /// The models a request went without Daybreak for while it was on,
    /// since the catalog said nothing of their programs, each once. A new
    /// receiver replaces the one taken before.
    pub fn unconfirmed(&self) -> tokio::sync::mpsc::UnboundedReceiver<String> {
        let (sender, receiver) = tokio::sync::mpsc::unbounded_channel();
        *lock(&self.inner.notices) = Some(sender);
        receiver
    }

    fn tell_unconfirmed(&self, model: &str) {
        let first = lock(&self.inner.unconfirmed).insert(model.to_string());
        if !first {
            return;
        }
        let sender = lock(&self.inner.notices).clone();
        if let Some(sender) = sender {
            let _ = sender.send(model.to_string());
        }
    }

    fn cached(&self, account: &str) -> Option<Catalog> {
        lock(&self.inner.catalogs).get(account).cloned()
    }

    fn store(&self, account: &str, catalog: Catalog) {
        lock(&self.inner.catalogs).insert(account.to_string(), catalog);
    }

    /// Takes in a response's `X-Models-Etag`. The same version as the
    /// catalog's keeps it five more minutes, and another has it fetched again
    /// at the next request, as Codex does.
    pub(super) fn seen_etag(&self, account: &str, headers: &reqwest::header::HeaderMap) {
        let Some(etag) = headers
            .get(MODELS_ETAG_HEADER)
            .and_then(|value| value.to_str().ok())
        else {
            return;
        };
        let mut catalogs = lock(&self.inner.catalogs);
        if let Some(catalog) = catalogs.get_mut(account) {
            catalog.checked = (catalog.etag.as_deref() == Some(etag)).then(Instant::now);
        }
    }
}

impl OpenAIClient {
    /// What a request of `model` with `auth` names as its cyber access
    /// program, under `daybreak`. Only ChatGPT login requests name one. A
    /// model that lists programs but no Daybreak one is an error while
    /// Daybreak is on.
    pub(super) async fn access_programs(
        &self,
        daybreak: &Daybreak,
        auth: &OpenAIAuth,
        model: &str,
    ) -> Result<Option<AccessPrograms>, Error> {
        let OpenAIAuth::ChatGptOAuth(credentials) = auth else {
            return Ok(None);
        };
        let programs = self
            .catalog_programs(daybreak, auth, &credentials.account_id, model)
            .await;
        let enabled = daybreak.enabled();
        match daybreak_choice(programs.as_deref(), enabled) {
            DaybreakChoice::Send(cyber) => Ok(Some(AccessPrograms { cyber })),
            DaybreakChoice::Omit => Ok(None),
            DaybreakChoice::Unconfirmed => {
                if enabled {
                    daybreak.tell_unconfirmed(model);
                }
                Ok(None)
            }
            DaybreakChoice::Unavailable => Err(Error::InvalidRequest(format!(
                "Daybreak isn't available for {model} on this ChatGPT login."
            ))),
        }
    }

    /// The programs the catalog of `account` lists for `model`, fetching
    /// the catalog when it isn't fresh.
    async fn catalog_programs(
        &self,
        daybreak: &Daybreak,
        auth: &OpenAIAuth,
        account: &str,
        model: &str,
    ) -> Option<Vec<CyberProgram>> {
        if let Some(catalog) = daybreak.cached(account).filter(Catalog::fresh) {
            return catalog.programs(model);
        }
        let _refresh = daybreak.inner.refresh.lock().await;
        // Another request may have fetched it while this one waited.
        let earlier = daybreak.cached(account);
        if let Some(catalog) = earlier.as_ref().filter(|catalog| catalog.fresh()) {
            return catalog.programs(model);
        }
        let fetched = tokio::time::timeout(CATALOG_TIMEOUT, self.fetch_catalog(auth)).await;
        let catalog = match fetched {
            Ok(Ok((models, etag))) => Catalog {
                checked: Some(Instant::now()),
                models: Some(Arc::new(models)),
                etag,
            },
            // A rejected login is tried again at the next request, which
            // may have new credentials by then. It answers at once.
            Ok(Err(Error::ProviderError {
                status: Some(401), ..
            })) => {
                log::warn!("arko_ai: The ChatGPT model catalog refused the login.");
                return None;
            }
            // Other failures keep the catalog that worked last, until the
            // next try.
            Ok(Err(error)) => {
                log::warn!("arko_ai: Couldn't read the ChatGPT model catalog ({error}).");
                Catalog {
                    checked: Some(Instant::now()),
                    ..earlier.unwrap_or(Catalog {
                        checked: None,
                        models: None,
                        etag: None,
                    })
                }
            }
            Err(_) => {
                log::warn!(
                    "arko_ai: The ChatGPT model catalog took over {} s to answer.",
                    CATALOG_TIMEOUT.as_secs()
                );
                Catalog {
                    checked: Some(Instant::now()),
                    ..earlier.unwrap_or(Catalog {
                        checked: None,
                        models: None,
                        etag: None,
                    })
                }
            }
        };
        daybreak.store(account, catalog.clone());
        catalog.programs(model)
    }

    /// The programs each model of the catalog lists for `auth`, with the
    /// catalog's `ETag`.
    async fn fetch_catalog(
        &self,
        auth: &OpenAIAuth,
    ) -> Result<(HashMap<String, Vec<CyberProgram>>, Option<String>), Error> {
        let (body, etag) = self.fetch_catalog_body(auth).await?;
        Ok((catalog_programs(&body), etag))
    }

    /// The catalog `auth` gets, as it came, with its `ETag`.
    async fn fetch_catalog_body(
        &self,
        auth: &OpenAIAuth,
    ) -> Result<(Value, Option<String>), Error> {
        let base = self.base_url.as_deref().unwrap_or(CODEX_BASE_URL);
        let url = format!(
            "{}/models?client_version={CODEX_CATALOG_VERSION}",
            base.trim_end_matches('/')
        );
        let mut builder = Self::apply_auth_headers(auth, self.http_client.get(url))
            .header(ACCEPT, "application/json");
        if let Some(originator) = &self.originator {
            builder = builder.header("originator", originator);
        }
        if let Some(user_agent) = &self.user_agent {
            builder = builder.header(reqwest::header::USER_AGENT, user_agent);
        }
        let response = builder.send().await?;
        if !response.status().is_success() {
            return Err(
                Error::from_response("ChatGPT model catalog request failed", response).await,
            );
        }
        let etag = response
            .headers()
            .get(ETAG)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        Ok((response.json().await?, etag))
    }
}

/// The programs each model of a catalog lists (`available_access_programs`,
/// Codex's `ModelAccessPrograms`), leaving out programs a later version
/// adds, and models that list none.
fn catalog_programs(body: &Value) -> HashMap<String, Vec<CyberProgram>> {
    body["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|model| {
            let slug = model["slug"].as_str()?;
            let cyber = model
                .pointer("/available_access_programs/cyber")?
                .as_array()?;
            let programs = cyber
                .iter()
                .filter_map(|program| serde_json::from_value(program.clone()).ok())
                .collect();
            Some((slug.to_string(), programs))
        })
        .collect()
}

#[cfg(test)]
#[path = "daybreak_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "daybreak_live_tests.rs"]
mod live_tests;
