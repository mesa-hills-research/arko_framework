//! Daybreak gives broader access for authorized cybersecurity work. As in
//! Codex, requests over a ChatGPT login select a program
//! (`access_programs.cyber`) from the login's Codex catalog for that model.
//!
//! With Daybreak enabled, the client selects Daybreak Blue or falls back to
//! Daybreak Red. If the model lists programs but neither Daybreak option, the
//! client rejects the request before sending it. Disabling Daybreak selects
//! `standard`. If the catalog has no information for the model, the client
//! omits the program and the server default applies.
//!
//! See `program_for_turn` in openai/codex `codex-rs/tui/src/daybreak.rs` and
//! `for_auth` in `codex-rs/core/src/cyber_access_program.rs`.
//!
//! The catalog (`GET {base}/models?client_version=...`) lists what each
//! model offers this login. It is fetched the first time a request needs it,
//! kept for five minutes and fetched again sooner when a response's
//! `X-Models-Etag` says it changed, as Codex keeps it
//! (`codex-rs/models-manager/src/manager.rs`). A fetch that fails or takes
//! over five seconds leaves the programs unknown until the next try.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use futures::FutureExt;
use futures::future::{BoxFuture, Shared};
use reqwest::header::{ACCEPT, ETAG};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{CODEX_BASE_URL, OpenAIAuth, OpenAIClient};
use crate::error::Error;
use crate::input_limit::CODEX_CATALOG_VERSION;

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
/// asked, for every clone. Every [`LLMClient`](crate::LLMClient) has one
/// ([`LLMClient::daybreak`](crate::LLMClient::daybreak)), which all its
/// requests go by. Until it is turned on or off, requests name no program
/// and fetch no catalog.
#[derive(Clone, Default)]
pub struct Daybreak {
    inner: Arc<Inner>,
}

#[derive(Default)]
struct Inner {
    /// The default setting ([`UNSET`], [`OFF`], or [`ON`]).
    setting: AtomicU8,
    /// Choices that take precedence over the default, by model ID.
    models: Mutex<BTreeMap<String, bool>>,
    /// The catalog of each ChatGPT account, by account ID.
    catalogs: Mutex<HashMap<String, Entry>>,
    /// The models whose programs couldn't be confirmed, each said once.
    unconfirmed: Mutex<HashSet<String>>,
    /// Where those models are said ([`Daybreak::unconfirmed`]).
    notices: Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>,
}

/// A catalog being fetched, which every request that needs it meanwhile
/// waits for, without a lock.
type Fetch = Shared<BoxFuture<'static, Catalog>>;

/// One account's catalog, or its fetch.
enum Entry {
    Ready(Catalog),
    Fetching(Fetch),
}

/// What a request finds of an account's catalog.
enum Look {
    Fresh(Catalog),
    Fetching(Fetch),
    /// None fresh, with the models of the last catalog.
    Old(Option<Arc<HashMap<String, Vec<CyberProgram>>>>),
}

/// One account's catalog.
#[derive(Clone)]
struct Catalog {
    /// When it was fetched or tried, or `None` when it must be fetched
    /// again before use.
    checked: Option<Instant>,
    /// The programs of each model the catalog lists them for. `None` when
    /// the fetch failed, so they are unknown.
    models: Option<Arc<HashMap<String, Vec<CyberProgram>>>>,
    /// The models are those of an earlier catalog, kept as a fetch of a new
    /// one failed. They still name `standard`, but never a Daybreak program
    /// the new one may have withdrawn.
    stale: bool,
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

    /// The models to keep should the next fetch fail.
    fn kept(&self) -> Option<Arc<HashMap<String, Vec<CyberProgram>>>> {
        self.models.clone()
    }
}

const UNSET: u8 = 0;
const OFF: u8 = 1;
const ON: u8 = 2;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl std::fmt::Debug for Daybreak {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let setting = match self.inner.setting.load(Ordering::SeqCst) {
            ON => "on",
            OFF => "off",
            _ => "unset",
        };
        f.debug_struct("Daybreak")
            .field("setting", &setting)
            .finish_non_exhaustive()
    }
}

impl Daybreak {
    /// Daybreak on when `enabled`, else off, with no catalog yet.
    pub fn new(enabled: bool) -> Self {
        let daybreak = Self::default();
        daybreak.set_enabled(enabled);
        daybreak
    }

    /// Whether Daybreak is on by default.
    pub fn enabled(&self) -> bool {
        self.inner.setting.load(Ordering::SeqCst) == ON
    }

    /// Whether it was turned on or off, so requests name a program.
    pub fn is_set(&self) -> bool {
        self.inner.setting.load(Ordering::SeqCst) != UNSET
    }

    /// Sets the default from the next request. A model's own setting stays.
    pub fn set_enabled(&self, enabled: bool) {
        let setting = if enabled { ON } else { OFF };
        self.inner.setting.store(setting, Ordering::SeqCst);
    }

    /// Turns Daybreak on or off for the model with ID `id` from the next
    /// request. `None` returns it to the default. Setting a model before
    /// choosing a default sets the default to off.
    pub fn set_for_model(&self, id: &str, enabled: Option<bool>) {
        if let Some(enabled) = enabled {
            lock(&self.inner.models).insert(id.to_string(), enabled);
            let _ =
                self.inner
                    .setting
                    .compare_exchange(UNSET, OFF, Ordering::SeqCst, Ordering::SeqCst);
        } else {
            lock(&self.inner.models).remove(id);
        }
    }

    /// Each model that has its own setting, by ID.
    pub fn model_settings(&self) -> BTreeMap<String, bool> {
        lock(&self.inner.models).clone()
    }

    /// Whether Daybreak is on for the model with ID `id`.
    pub fn enabled_for(&self, id: &str) -> bool {
        let setting = lock(&self.inner.models).get(id).copied();
        setting.unwrap_or_else(|| self.enabled())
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

    /// What there is of `account`'s catalog now.
    fn look(&self, account: &str) -> Look {
        match lock(&self.inner.catalogs).get(account) {
            Some(Entry::Ready(catalog)) if catalog.fresh() => Look::Fresh(catalog.clone()),
            Some(Entry::Ready(catalog)) => Look::Old(catalog.kept()),
            Some(Entry::Fetching(under_way)) => Look::Fetching(under_way.clone()),
            None => Look::Old(None),
        }
    }

    /// Makes `fetch` the fetch of `account`'s catalog, unless another
    /// request started one or fetched it meanwhile.
    fn start(&self, account: &str, fetch: Fetch) -> Look {
        let mut catalogs = lock(&self.inner.catalogs);
        match catalogs.get(account) {
            Some(Entry::Ready(catalog)) if catalog.fresh() => Look::Fresh(catalog.clone()),
            Some(Entry::Fetching(under_way)) => Look::Fetching(under_way.clone()),
            _ => {
                catalogs.insert(account.to_string(), Entry::Fetching(fetch.clone()));
                Look::Fetching(fetch)
            }
        }
    }

    /// Keeps `catalog` as the result of `fetch`, unless a later fetch
    /// started since.
    fn fetched(&self, account: &str, fetch: &Fetch, catalog: Catalog) {
        let mut catalogs = lock(&self.inner.catalogs);
        if let Some(Entry::Fetching(under_way)) = catalogs.get(account)
            && under_way.ptr_eq(fetch)
        {
            catalogs.insert(account.to_string(), Entry::Ready(catalog));
        }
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
        if let Some(Entry::Ready(catalog)) = catalogs.get_mut(account) {
            catalog.checked = (catalog.etag.as_deref() == Some(etag)).then(Instant::now);
        }
    }
}

impl OpenAIClient {
    /// The cyber access program under `daybreak`. A setting names the
    /// registry `id`, while the catalog uses the request's `model` (which
    /// drops the snapshot date on some models).
    pub(super) async fn access_programs(
        &self,
        daybreak: &Daybreak,
        auth: &OpenAIAuth,
        id: &str,
        model: &str,
    ) -> Result<Option<AccessPrograms>, Error> {
        let OpenAIAuth::ChatGptOAuth(credentials) = auth else {
            return Ok(None);
        };
        if !daybreak.is_set() {
            return Ok(None);
        }
        let catalog = self.catalog(daybreak, auth, &credentials.account_id).await;
        let enabled = daybreak.enabled_for(id);
        let choice = match daybreak_choice(catalog.programs(model).as_deref(), enabled) {
            // An earlier catalog, kept as a new one couldn't be fetched,
            // neither grants Daybreak nor refuses it.
            DaybreakChoice::Send(CyberProgram::DaybreakBlue | CyberProgram::DaybreakRed)
            | DaybreakChoice::Unavailable
                if catalog.stale =>
            {
                DaybreakChoice::Unconfirmed
            }
            choice => choice,
        };
        match choice {
            DaybreakChoice::Send(cyber) => Ok(Some(AccessPrograms { cyber })),
            DaybreakChoice::Omit => Ok(None),
            DaybreakChoice::Unconfirmed => {
                if enabled {
                    daybreak.tell_unconfirmed(model);
                }
                Ok(None)
            }
            DaybreakChoice::Unavailable => Err(Error::DaybreakUnavailable {
                model: model.to_string(),
            }),
        }
    }

    /// The catalog of `account`, fetched when it isn't fresh. Requests that
    /// need it while it is fetched wait for that fetch, and no lock is held
    /// while they wait.
    async fn catalog(&self, daybreak: &Daybreak, auth: &OpenAIAuth, account: &str) -> Catalog {
        let fetch = match daybreak.look(account) {
            Look::Fresh(catalog) => return catalog,
            Look::Fetching(fetch) => fetch,
            Look::Old(kept) => {
                let (client, auth) = (self.clone(), auth.clone());
                let fetch = async move { client.load_catalog(&auth, kept).await }
                    .boxed()
                    .shared();
                match daybreak.start(account, fetch) {
                    Look::Fresh(catalog) => return catalog,
                    Look::Fetching(fetch) => fetch,
                    Look::Old(_) => unreachable!("a fetch starts or is under way"),
                }
            }
        };
        let catalog = fetch.clone().await;
        daybreak.fetched(account, &fetch, catalog.clone());
        catalog
    }

    /// Fetches the current catalog for `auth`. On failure or timeout
    /// ([`CATALOG_TIMEOUT`]), keeps the previous models (`kept`) as stale or
    /// leaves them unknown until the next attempt five minutes later. Codex
    /// also retains the last catalog (see `fetch_and_update_models` in
    /// `codex-rs/models-manager/src/manager.rs`).
    ///
    /// A rejected login returns immediately and clears the models as Codex
    /// does. They stay unknown until the next request retries with
    /// potentially updated credentials.
    async fn load_catalog(
        &self,
        auth: &OpenAIAuth,
        kept: Option<Arc<HashMap<String, Vec<CyberProgram>>>>,
    ) -> Catalog {
        let failed = |checked| Catalog {
            checked,
            stale: kept.is_some(),
            models: kept.clone(),
            etag: None,
        };
        match tokio::time::timeout(CATALOG_TIMEOUT, self.fetch_catalog(auth)).await {
            Ok(Ok((models, etag))) => Catalog {
                checked: Some(Instant::now()),
                models: Some(Arc::new(models)),
                stale: false,
                etag,
            },
            Ok(Err(
                error @ Error::ProviderError {
                    status: Some(401 | 403),
                    ..
                },
            )) => {
                log::warn!("arko_ai: The ChatGPT model catalog refused the login ({error}).");
                Catalog {
                    checked: None,
                    models: None,
                    stale: false,
                    etag: None,
                }
            }
            Ok(Err(error)) => {
                log::warn!("arko_ai: Couldn't read the ChatGPT model catalog ({error}).");
                failed(Some(Instant::now()))
            }
            Err(_) => {
                log::warn!(
                    "arko_ai: The ChatGPT model catalog took over {} s to answer.",
                    CATALOG_TIMEOUT.as_secs()
                );
                failed(Some(Instant::now()))
            }
        }
    }

    /// Fetches this login's catalog if needed, sharing the fetch with requests.
    async fn login_catalog(&self, daybreak: &Daybreak) -> Option<Catalog> {
        let auth = self.snapshot_auth().await;
        let OpenAIAuth::ChatGptOAuth(credentials) = &auth else {
            return None;
        };
        Some(self.catalog(daybreak, &auth, &credentials.account_id).await)
    }

    pub(crate) async fn prefetch_catalog(&self, daybreak: &Daybreak) {
        self.login_catalog(daybreak).await;
    }

    /// The models this login's catalog offers Daybreak on, if known.
    pub(crate) async fn daybreak_models(&self, daybreak: &Daybreak) -> Option<Vec<String>> {
        let catalog = self.login_catalog(daybreak).await?;
        if catalog.stale {
            return None;
        }
        let mut offered: Vec<_> = catalog
            .models?
            .iter()
            .filter(|(_, programs)| {
                matches!(
                    daybreak_choice(Some(programs), true),
                    DaybreakChoice::Send(_)
                )
            })
            .map(|(model, _)| model.clone())
            .collect();
        offered.sort_unstable();
        Some(offered)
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
