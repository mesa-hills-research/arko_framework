//! Opt-in interactive background jobs with explicit and inferred input notices.
//!
//! Program declarations travel over a dedicated stream. Prompt rules report
//! possible input only. Silence and descriptor writability are never detectors.
mod calls;
mod checks;
mod detection;
mod guard;
mod io;
mod monitor;
mod monitor_tools;
mod outbox;
mod runner;
mod tools;
mod warnings;

pub(crate) use calls::moved_result;
pub use calls::{
    CALL_NOTE_CHARS, CallOutput, ForegroundCall, HeldCall, IN_THE_BACKGROUND, JobInfo, JobKind,
};
pub use detection::PromptRule;
pub use guard::{CommandGuard, CommandRefusal, CommandRule, RuleAction, ShellDialect};
pub use monitor::{
    AlertKind, CheckChange, JobAlert, MonitorInfo, MonitorLifetime, MonitorLimits, MonitorOptions,
    MonitorStarted, MonitorTrigger, WORKERS_RECHECK, WorkerLiveness,
};
pub use monitor_tools::MonitorTool;
pub use outbox::note_wakes;
pub use tools::TerminalTool;
pub use warnings::DEFAULT_WARNINGS_WAKE_WITHIN;

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot, watch};
use uuid::Uuid;

use crate::{TaskContext, ToolRegistry, UserCommand};
use detection::Detector;

type Result<T> = std::result::Result<T, TerminalError>;

#[derive(Debug, thiserror::Error)]
pub enum TerminalError {
    #[error("{0}")]
    Invalid(String),
    #[error("terminal job not found or owned by another task")]
    NotOwned,
    #[error("terminal view changed. Read status before sending input")]
    StaleView,
    #[error("terminal job has finished")]
    Finished,
    /// The [`CommandGuard`] refused the command.
    #[error(transparent)]
    Refused(#[from] CommandRefusal),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone)]
pub struct TerminalConfig {
    pub directory: PathBuf,
    pub shell: PathBuf,
    /// Arguments before the command string. Defaults to `-c` for `sh`, or
    /// `/D /S /C` for `cmd`.
    pub shell_args: Vec<String>,
    pub output_buffer_bytes: usize,
    pub max_log_bytes: u64,
    pub excerpt_bytes: usize,
    pub prompt_quiet_ms: u64,
    pub prompt_rules: Vec<PromptRule>,
    pub default_timeout: Option<Duration>,
    /// PTY jobs get [`QUIET_TERMINAL_ENVIRONMENT`] on top of the host's
    /// environment (default `true`), so programs that see a terminal print
    /// plain UTF-8 text without colours or pagers. Full-screen programs
    /// (editors, `top`, `less`) refuse to run or degrade under `TERM=dumb`.
    /// Set `false` to give PTY jobs the host's environment unchanged. Pipe
    /// jobs always get it unchanged.
    pub quiet_terminal_environment: bool,
    /// Command guard. On by default. It refuses commands that would delete,
    /// move, overwrite, or reformat a protected path or a path outside the
    /// job's working directory. Protected paths are the filesystem root,
    /// drive roots, the home directory and its parents, top-level and system
    /// directories, mounted volumes, and devices. See [`CommandGuard`] for the
    /// opt-ins.
    pub command_guard: CommandGuard,
    /// Value written to `/proc/self/oom_score_adj` for each child process on
    /// Linux (default `Some(500)`, clamped to `-1000..=1000`). Raising it
    /// makes the kernel OOM killer end a runaway command before the host
    /// process. Set `None` to leave the child at the host's score. Ignored
    /// outside Linux, and write errors are ignored so restricted sandboxes
    /// still spawn jobs.
    pub oom_score_adj: Option<i16>,
    /// Optional per-command memory limit in bytes. Defaults to `None`.
    ///
    /// - On Linux with a systemd user session, each job runs in a transient
    ///   `systemd-run --user --scope` cgroup with `MemoryMax` set to this
    ///   limit and `MemorySwapMax=0`. Without a user session there is no hard
    ///   cap. The fallback keeps [`oom_score_adj`](Self::oom_score_adj) and
    ///   avoids `RLIMIT_AS` because it breaks runtimes that reserve large
    ///   amounts of virtual memory.
    /// - Windows applies `JOB_OBJECT_LIMIT_JOB_MEMORY` to the job and its
    ///   descendants together.
    /// - macOS has no unprivileged hard limit on physical memory for
    ///   arbitrary child runtimes, so this setting has no effect there.
    pub memory_max_bytes: Option<u64>,
}

/// The UTF-8 locale PTY jobs get, set to `C.UTF-8`, except on macOS, which may
/// not have it (a shell would then print locale warnings into the output),
/// where it is `en_US.UTF-8`.
pub const QUIET_TERMINAL_LOCALE: &str = if cfg!(target_os = "macos") {
    "en_US.UTF-8"
} else {
    "C.UTF-8"
};

/// Environment variables for PTY jobs on all platforms when
/// [`TerminalConfig::quiet_terminal_environment`] is enabled (the default).
/// They disable colour (`TERM=dumb`, `NO_COLOR=1`) and paging (`PAGER=cat`,
/// `GIT_PAGER=cat`). They also set `LANG`, `LC_CTYPE`, and `LC_ALL` to the
/// UTF-8 locale [`QUIET_TERMINAL_LOCALE`].
pub const QUIET_TERMINAL_ENVIRONMENT: [(&str, &str); 7] = [
    ("TERM", "dumb"),
    ("NO_COLOR", "1"),
    ("PAGER", "cat"),
    ("GIT_PAGER", "cat"),
    ("LANG", QUIET_TERMINAL_LOCALE),
    ("LC_CTYPE", QUIET_TERMINAL_LOCALE),
    ("LC_ALL", QUIET_TERMINAL_LOCALE),
];

impl TerminalConfig {
    /// The variables a job gets on top of the host's environment.
    pub(super) fn job_environment(
        &self,
        terminal: bool,
    ) -> &'static [(&'static str, &'static str)] {
        if terminal && self.quiet_terminal_environment {
            &QUIET_TERMINAL_ENVIRONMENT
        } else {
            &[]
        }
    }

    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
            shell: if cfg!(windows) { "cmd.exe" } else { "/bin/sh" }.into(),
            shell_args: if cfg!(windows) {
                vec!["/D", "/S", "/C"]
            } else {
                vec!["-c"]
            }
            .into_iter()
            .map(str::to_string)
            .collect(),
            output_buffer_bytes: 65_536,
            max_log_bytes: 4 * 1024 * 1024,
            excerpt_bytes: 2_000,
            prompt_quiet_ms: 150,
            prompt_rules: detection::default_rules(),
            default_timeout: None,
            quiet_terminal_environment: true,
            command_guard: CommandGuard::default(),
            oom_score_adj: Some(500),
            memory_max_bytes: None,
        }
    }

    /// Sets [`oom_score_adj`](Self::oom_score_adj), clamping any `Some` value
    /// to Linux's `-1000..=1000` range.
    pub fn with_oom_score_adj(mut self, score: Option<i16>) -> Self {
        self.oom_score_adj = score.map(|value| value.clamp(-1000, 1000));
        self
    }

    /// Sets [`memory_max_bytes`](Self::memory_max_bytes).
    pub fn with_memory_max_bytes(mut self, bytes: Option<u64>) -> Self {
        self.memory_max_bytes = bytes;
        self
    }
}

/// Kills the process group of every active [`TerminalManager`] job and monitor
/// check in this process at once (`SIGKILL` on Unix, no effect on Windows).
///
/// For a host about to exit without unwinding (`std::process::exit`), which
/// runs no destructors. On Unix each job starts a new session with `setsid`, so
/// the terminal's Ctrl-C does not reach it and it would outlive an abrupt exit
/// unless killed here. On Windows every job is bound to a
/// `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` Job Object, so OS process exit closes
/// the job handles and ends all descendants automatically.
///
/// Call it right before exiting, alongside
/// [`kill_stop_aware_commands`](crate::kill_stop_aware_commands) and
/// [`kill_mcp_servers`](crate::kill_mcp_servers). `arko_workflows`'
/// `stop_on_signals` calls it before exiting on a third signal.
pub fn kill_terminal_jobs() {
    io::kill_all();
}

#[derive(Debug, Clone)]
pub struct StartOptions {
    pub terminal: bool,
    pub detect_prompts: bool,
    pub timeout: Option<Duration>,
    /// The job is held for its host (default `false`). It sends no terminal
    /// updates and isn't listed until [`TerminalManager::release`] moves it
    /// to the background. For a host that waits for the job itself (a
    /// command run to completion) and may hand it to the agent later.
    pub held: bool,
    /// The arguments before the command for this job, instead of
    /// [`TerminalConfig::shell_args`] (default `None`).
    pub shell_args: Option<Vec<String>>,
    /// What [`TerminalManager::background_jobs`] shows as the command, for
    /// a host that wraps the command it was given. Defaults to `None`, which
    /// shows the command.
    pub label: Option<String>,
}
impl Default for StartOptions {
    fn default() -> Self {
        Self {
            terminal: true,
            detect_prompts: true,
            timeout: None,
            held: false,
            shell_args: None,
            label: None,
        }
    }
}

/// A job running in the background (not held), as
/// [`TerminalManager::background_jobs`] lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackgroundJob {
    pub owner: Uuid,
    pub job_id: Uuid,
    /// The command, or its [`StartOptions::label`].
    pub command: String,
    pub started: std::time::Instant,
}

/// A job that finished in the background (not held), as
/// [`TerminalManager::subscribe_finished`] reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobFinished {
    pub owner: Uuid,
    pub job_id: Uuid,
    pub state: JobState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Running,
    Succeeded,
    Failed,
    Cancelled,
    TimedOut,
    Interrupted,
}
impl JobState {
    pub fn is_terminal(self) -> bool {
        self != Self::Running
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InputSource {
    /// An application declared a request. This is not OS-level wait detection.
    Program { request_id: String },
    /// A configured rule matched output. It is always an inference.
    PromptRule { rule: String },
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InputNotice {
    pub source: InputSource,
    pub prompt: String,
    pub prompt_truncated: bool,
}

/// Whether PTY output shown to the agent loses its escape sequences, true on
/// Windows, where ConPTY adds its own (cursor moves, window titles, colour
/// resets) whatever the program prints. The log and byte offsets keep the
/// raw output.
const STRIPS_ESCAPES: bool = cfg!(windows);

/// The display text of an output window, its bytes as UTF-8 (invalid or
/// split sequences replaced), without escape sequences when `strip` is set
/// (cursor-forward moves become the spaces they stand for).
fn window_text(bytes: &[u8], strip: bool) -> String {
    let text = String::from_utf8_lossy(bytes);
    if strip {
        detection::strip_escapes(&text)
    } else {
        text.into_owned()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutputWindow {
    pub start: u64,
    pub end: u64,
    pub available_end: u64,
    /// True when the requested beginning is no longer in the output buffer.
    pub gap: bool,
    /// UTF-8 display of this byte range, replacing invalid/incomplete
    /// sequences. On Windows, PTY output is shown without escape sequences.
    /// `start`, `end`, and the log still count the raw bytes.
    pub text: String,
    /// Exact bytes when the display range contains invalid/incomplete UTF-8.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_hex: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalSnapshot {
    pub job_id: Uuid,
    pub revision: u64,
    pub state: JobState,
    pub input: Option<InputNotice>,
    pub exit_code: Option<i32>,
    pub error: Option<String>,
    pub output: OutputWindow,
    pub log_path: PathBuf,
    pub log_truncated: bool,
    /// Both modes retain combined arrival-order output. PTY mode adds terminal semantics.
    pub terminal: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Record {
    job_id: Uuid,
    owner: Uuid,
    revision: u64,
    state: JobState,
    input: Option<InputNotice>,
    exit_code: Option<i32>,
    error: Option<String>,
    terminal: bool,
    output_end: u64,
    log_truncated: bool,
    /// See [`StartOptions::held`]. False in records saved before it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    held: bool,
    /// The call that made the job (`None` outside a call, and in records
    /// saved before it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tool_call_id: Option<Uuid>,
    /// What lists show (see [`JobInfo::label`]). `None` in records saved
    /// before it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    /// The moved call the job runs, for a job made from one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    call: Option<CallRecord>,
    /// The host closed the manager while the job ran in the background,
    /// which stopped it. The next open lists it once with
    /// [`TerminalManager::interrupted_at_open`]. False in records saved
    /// before it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    stopped_by_close: bool,
    /// The open of the directory this record was made or loaded under (see
    /// `OPENS`). Not saved.
    #[serde(skip)]
    generation: u64,
    /// What a monitor watches, for a job that is one. A monitor of a kind
    /// this version doesn't know reads as `None`.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "monitor::readable_record"
    )]
    monitor: Option<monitor::MonitorRecord>,
}

/// The moved call a job runs. See [`TerminalManager::adopt_call`].
#[derive(Debug, Clone, Serialize, Deserialize)]
struct CallRecord {
    tool_name: String,
}

#[derive(Debug)]
struct JobData {
    record: Record,
    output: VecDeque<u8>,
    last_event: Option<TerminalSnapshot>,
    /// Who stopped the job, once someone did.
    stopped_by: Option<calls::StopCause>,
    /// What a moved call's job tells its owner as it ends, in place of its
    /// snapshot.
    note: Option<String>,
    /// A running monitor's timing.
    monitor: Option<monitor::Arming>,
    /// The state the job's actor decided it ends in, while the actor winds
    /// it down (it kills, waits for, and drains the process, or gives a call
    /// its grace). Set as the decision is made and cleared by
    /// [`finish`](Self::finish). Not saved, so a job that never finishes is
    /// running on disk and interrupted at the next open.
    ending: Option<JobState>,
    /// Holds the job's runner at its end decision, for a test.
    #[cfg(test)]
    end_barrier: Option<Arc<EndBarrier>>,
}

/// Holds a job's runner at its end decision, once it has marked the job
/// ending and before it winds it down, so a test can act in between. Each
/// side waits a bounded time, so a test that fails doesn't hang the job.
#[cfg(test)]
#[derive(Debug, Default)]
pub(super) struct EndBarrier {
    reached: tokio::sync::Notify,
    released: tokio::sync::Notify,
}

#[cfg(test)]
impl EndBarrier {
    /// The runner's side, until the test releases it.
    async fn hold(&self) {
        self.reached.notify_one();
        let _ = tokio::time::timeout(Duration::from_secs(10), self.released.notified()).await;
    }

    /// Waits until the runner is held at its end decision.
    pub(super) async fn reached(&self) {
        tokio::time::timeout(Duration::from_secs(10), self.reached.notified())
            .await
            .expect("the job reached its end decision");
    }

    pub(super) fn release(&self) {
        self.released.notify_one();
    }
}

impl JobData {
    fn new(record: Record) -> Self {
        Self {
            record,
            output: VecDeque::new(),
            last_event: None,
            stopped_by: None,
            note: None,
            monitor: None,
            ending: None,
            #[cfg(test)]
            end_barrier: None,
        }
    }

    /// The job runs, and no one has decided it ends.
    fn running(&self) -> bool {
        self.record.state == JobState::Running && self.ending.is_none()
    }

    /// The job's actor decided it ends in `state`. Observers see it ending
    /// from now on.
    fn decide(&mut self, state: JobState) {
        self.ending.get_or_insert(state);
    }

    /// Records the job's end in `state` with `error`, saving it before it's
    /// published. A record that can't be saved ends `Failed`. Returns the
    /// snapshot to publish. Each job's actor calls it once, under the job's
    /// lock, as its last change.
    fn finish(
        &mut self,
        config: &TerminalConfig,
        state: JobState,
        error: Option<String>,
    ) -> TerminalSnapshot {
        debug_assert!(!self.record.state.is_terminal(), "a job ends once");
        self.ending = None;
        if let Some(arming) = self.monitor.as_mut() {
            arming.paused = false;
        }
        self.record.state = state;
        self.record.error = error;
        self.record.input = None;
        self.record.revision += 1;
        if let Err(error) = persist(config, &self.record) {
            self.record.state = JobState::Failed;
            self.record.error = Some(format!("could not persist terminal result: {error}"));
        }
        self.snapshot(config, None, config.excerpt_bytes)
            .expect("valid output window")
    }

    fn snapshot(
        &self,
        config: &TerminalConfig,
        after: Option<u64>,
        limit: usize,
    ) -> Result<TerminalSnapshot> {
        let end = self.record.output_end;
        let base = end - self.output.len() as u64;
        let requested = after.unwrap_or(end.saturating_sub(limit as u64));
        if requested > end {
            return Err(TerminalError::Invalid(
                "output cursor is beyond this job's output".into(),
            ));
        }
        let start = requested.max(base);
        let take = limit.min((end - start) as usize);
        let bytes = self
            .output
            .iter()
            .skip((start - base) as usize)
            .take(take)
            .copied()
            .collect::<Vec<_>>();
        Ok(TerminalSnapshot {
            job_id: self.record.job_id,
            revision: self.record.revision,
            state: self.record.state,
            input: self.record.input.clone(),
            exit_code: self.record.exit_code,
            error: self.record.error.clone(),
            output: OutputWindow {
                start,
                end: start + take as u64,
                available_end: end,
                gap: requested < base,
                text: window_text(&bytes, STRIPS_ESCAPES && self.record.terminal),
                raw_hex: std::str::from_utf8(&bytes)
                    .is_err()
                    .then(|| bytes.iter().map(|byte| format!("{byte:02x}")).collect()),
            },
            log_path: config
                .directory
                .join(self.record.job_id.to_string())
                .join("output.log"),
            log_truncated: self.record.log_truncated,
            terminal: self.record.terminal,
        })
    }
}

pub(super) enum Control {
    Input {
        revision: u64,
        text: String,
        response: oneshot::Sender<Result<()>>,
    },
}
struct Job {
    data: Arc<Mutex<JobData>>,
    /// The directory the job started in, for checking input typed into a
    /// shell it runs. `None` for jobs restored from an earlier process.
    working_directory: Option<PathBuf>,
    /// The command as [`BackgroundJob`] shows it, and when it started
    /// (empty for jobs restored from an earlier process, which never run).
    command: String,
    started: std::time::Instant,
    controls: mpsc::Sender<Control>,
    cancel: watch::Sender<bool>,
    changes: watch::Receiver<u64>,
    done: watch::Receiver<bool>,
}

fn completed_job(data: Arc<Mutex<JobData>>) -> Arc<Job> {
    let (controls, _) = mpsc::channel(1);
    let (cancel, _) = watch::channel(false);
    let (_, changes) = watch::channel(data.lock().unwrap().record.revision);
    let (_, done) = watch::channel(true);
    Arc::new(Job {
        data,
        working_directory: None,
        command: String::new(),
        started: std::time::Instant::now(),
        controls,
        cancel,
        changes,
        done,
    })
}

#[derive(Clone)]
struct RuntimeBinding {
    sender: mpsc::WeakSender<UserCommand>,
    pending: Arc<Mutex<HashSet<Uuid>>>,
}

/// Share one manager across tools. It owns jobs. Dropping it cancels running jobs.
/// Its directory is exclusive. On process restart, previous running jobs become
/// interrupted records. Their PIDs are never trusted, reattached, or rerun.
pub struct TerminalManager {
    config: TerminalConfig,
    detector: Arc<Detector>,
    jobs: Mutex<HashMap<Uuid, Arc<Job>>>,
    runtimes: Mutex<HashMap<Uuid, RuntimeBinding>>,
    closing: std::sync::atomic::AtomicBool,
    /// The command guard's `allow_outside_workspace`, which can change
    /// while jobs run.
    allow_outside_workspace: std::sync::atomic::AtomicBool,
    /// Where jobs that finish in the background are reported.
    finished: tokio::sync::broadcast::Sender<JobFinished>,
    /// The calls running in the foreground that can move to the
    /// background, oldest first, and the last registration's number.
    foreground: Mutex<(Vec<calls::Foreground>, u64)>,
    /// Changes as `foreground` does.
    foreground_changes: watch::Sender<u64>,
    /// After how long calls move to the background by themselves.
    background_after: Mutex<Option<Duration>>,
    /// The jobs that were running when the last process stopped.
    interrupted: Mutex<Vec<JobInfo>>,
    /// Each owner's monitor news.
    outboxes: Mutex<HashMap<Uuid, outbox::Outbox>>,
    /// Where news that should wake an idle owner is announced.
    alerts: tokio::sync::broadcast::Sender<JobAlert>,
    monitor_limits: Mutex<MonitorLimits>,
    /// What decides when monitors warn their owners, and whether that
    /// wakes them.
    wake_rules: Mutex<warnings::WakeRules>,
    /// Changes when monitors should plan their timed events again.
    monitor_timing: watch::Sender<u64>,
    /// What says whether owners' workers run, for the monitors that last
    /// while they do, held weakly.
    worker_liveness: Mutex<Vec<Weak<dyn WorkerLiveness>>>,
    _directory_lock: Arc<std::fs::File>,
    /// Which open of the directory this manager is (see `OPENS`).
    generation: u64,
}
impl std::fmt::Debug for TerminalManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TerminalManager")
            .field("directory", &self.config.directory)
            .finish_non_exhaustive()
    }
}

impl TerminalManager {
    pub fn new(mut config: TerminalConfig) -> Result<Arc<Self>> {
        if config.output_buffer_bytes < 1024
            || config.excerpt_bytes == 0
            || config.excerpt_bytes > config.output_buffer_bytes
            || config.max_log_bytes == 0
            || config.prompt_quiet_ms == 0
            || config.prompt_quiet_ms > 60_000
            || config.memory_max_bytes == Some(0)
            || config.default_timeout.is_some_and(|value| {
                value.is_zero() || std::time::Instant::now().checked_add(value).is_none()
            })
        {
            return Err(TerminalError::Invalid("invalid terminal limits".into()));
        }
        let detector = Arc::new(
            Detector::new(&config.prompt_rules)
                .map_err(|e| TerminalError::Invalid(e.to_string()))?,
        );
        std::fs::create_dir_all(&config.directory)?;
        config.directory = config.directory.canonicalize()?;
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(config.directory.join(".lock"))?;
        lock.try_lock().map_err(|error| {
            TerminalError::Invalid(format!("terminal directory is already in use: {error}"))
        })?;
        let generation = {
            let mut opens = OPENS.lock().unwrap();
            let open = opens.entry(config.directory.clone()).or_insert(0);
            *open += 1;
            *open
        };
        let manager = Arc::new(Self {
            allow_outside_workspace: config.command_guard.allow_outside_workspace.into(),
            config,
            detector,
            jobs: Mutex::new(HashMap::new()),
            runtimes: Mutex::new(HashMap::new()),
            closing: false.into(),
            finished: tokio::sync::broadcast::channel(64).0,
            foreground: Mutex::default(),
            foreground_changes: watch::Sender::new(0),
            background_after: Mutex::default(),
            interrupted: Mutex::default(),
            outboxes: Mutex::default(),
            alerts: tokio::sync::broadcast::channel(64).0,
            monitor_limits: Mutex::default(),
            wake_rules: Mutex::default(),
            monitor_timing: watch::Sender::new(0),
            worker_liveness: Mutex::default(),
            _directory_lock: Arc::new(lock),
            generation,
        });
        let mut interrupted = Vec::new();
        // Forgotten jobs leave folders without a record, and a long-lived
        // directory holds thousands. A folder the last open found so isn't
        // looked into again. One that isn't listed is read, as is every
        // folder when the list is missing or isn't this version's.
        let listed = std::fs::read_to_string(manager.config.directory.join(NO_RECORD_FILE))
            .unwrap_or_default();
        let mut lines = listed.lines();
        let known: HashSet<&str> = if lines.next() == Some(NO_RECORD_HEADER) {
            lines.collect()
        } else {
            HashSet::new()
        };
        let mut without_record = Vec::new();
        for entry in std::fs::read_dir(&manager.config.directory)? {
            let entry = entry?;
            let name = entry.file_name();
            if let Some(name) = name.to_str().filter(|name| known.contains(name)) {
                without_record.push(name.to_string());
                continue;
            }
            let path = entry.path().join("job.json");
            match std::fs::metadata(&path) {
                Ok(metadata) if metadata.is_file() => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    without_record.extend(name.to_str().map(str::to_string));
                    continue;
                }
                _ => continue,
            }
            let mut record: Record = serde_json::from_slice(&std::fs::read(&path)?)?;
            if path
                .parent()
                .and_then(Path::file_name)
                .and_then(|name| name.to_str())
                != Some(&record.job_id.to_string())
            {
                return Err(TerminalError::Invalid(
                    "job record ID does not match its directory".into(),
                ));
            }
            // A held job ran in the foreground, so its call is in doubt and
            // recovered as a call, not told as a background job.
            if (record.state == JobState::Running || record.stopped_by_close) && !record.held {
                interrupted.push(calls::info(
                    &record,
                    record.label.clone().unwrap_or_default(),
                    std::time::Instant::now(),
                    false,
                ));
            }
            // Only a record this open changes is saved again.
            let changed = record.state == JobState::Running || record.stopped_by_close;
            // Listed once.
            record.stopped_by_close = false;
            record.generation = generation;
            if record.state == JobState::Running {
                record.state = JobState::Interrupted;
                record.input = None;
                record.revision += 1;
                record.error = Some(
                    "host stopped before recording completion. Inspect artifacts before retrying"
                        .into(),
                );
            }
            if changed {
                persist(&manager.config, &record)?;
            }
            let data = Arc::new(Mutex::new(JobData::new(record)));
            let id = data.lock().unwrap().record.job_id;
            manager.jobs.lock().unwrap().insert(id, completed_job(data));
        }
        if without_record.len() != known.len()
            || without_record
                .iter()
                .any(|name| !known.contains(name.as_str()))
        {
            let directory = &manager.config.directory;
            let text = format!("{NO_RECORD_HEADER}\n{}", without_record.join("\n"));
            // Only a cache, so a failed save costs the next open a look into each folder.
            if let Err(error) = replace_file(
                &directory.join(format!("{NO_RECORD_FILE}.tmp")),
                &directory.join(NO_RECORD_FILE),
                text.as_bytes(),
            ) {
                log::warn!("Could not save the list of job folders without a record: {error}");
            }
        }
        *manager.interrupted.lock().unwrap() = interrupted;
        io::start_memory_limit_probe(&manager.config);
        Ok(manager)
    }

    /// Sets the command guard's
    /// [`allow_outside_workspace`](CommandGuard::allow_outside_workspace)
    /// while the manager runs. It applies from the next `terminal_start`
    /// command or `terminal_input` text. Jobs already running keep going.
    pub fn set_allow_outside_workspace(&self, allow: bool) {
        self.allow_outside_workspace
            .store(allow, std::sync::atomic::Ordering::Release);
    }

    /// Whether the command guard allows destructive commands on paths
    /// outside the working directory, as last set.
    pub fn allows_outside_workspace(&self) -> bool {
        self.allow_outside_workspace
            .load(std::sync::atomic::Ordering::Acquire)
    }

    /// Checks a command run in `working_directory` against the command
    /// guard, with outside access as last set.
    fn check_command(&self, command: &str, working_directory: &Path) -> Result<()> {
        let guard = CommandGuard {
            allow_outside_workspace: self.allows_outside_workspace(),
            ..self.config.command_guard.clone()
        };
        guard.check(
            command,
            ShellDialect::from_shell(&self.config.shell),
            working_directory,
        )?;
        Ok(())
    }

    /// Registers the terminal tools ([`TerminalTool::NAMES`]) and the
    /// monitor tools ([`MonitorTool::NAMES`]). Add their names to an agent's
    /// allowlist to offer them.
    pub fn register_tools(self: &Arc<Self>, registry: &mut ToolRegistry) {
        for tool in TerminalTool::all(self.clone()) {
            registry.register(Arc::new(tool));
        }
        for tool in MonitorTool::all(self.clone()) {
            registry.register(Arc::new(tool));
        }
    }

    pub fn bind_runtime(self: &Arc<Self>, owner: Uuid, sender: mpsc::WeakSender<UserCommand>) {
        {
            let mut bindings = self.runtimes.lock().unwrap();
            if bindings
                .get(&owner)
                .and_then(|old| old.sender.upgrade())
                .zip(sender.upgrade())
                .is_some_and(|(old, new)| old.same_channel(&new))
            {
                return;
            }
            bindings.retain(|_, binding| binding.sender.strong_count() > 0);
            bindings.insert(
                owner,
                RuntimeBinding {
                    sender,
                    pending: Default::default(),
                },
            );
        }
        // Its monitors' warnings keep their usual time while it works.
        self.monitor_timing_changed();
        let replay = self
            .jobs
            .lock()
            .unwrap()
            .values()
            .filter_map(|job| {
                let data = job.data.lock().unwrap();
                (data.record.owner == owner)
                    .then(|| data.last_event.clone())
                    .flatten()
            })
            .collect::<Vec<_>>();
        for snapshot in replay {
            self.deliver(owner, snapshot);
        }
        self.flush_news(owner);
    }

    fn deliver(self: &Arc<Self>, owner: Uuid, snapshot: TerminalSnapshot) {
        let Some(binding) = self.runtimes.lock().unwrap().get(&owner).cloned() else {
            return;
        };
        let Some(sender) = binding.sender.upgrade() else {
            return;
        };
        let id = snapshot.job_id;
        if !binding.pending.lock().unwrap().insert(id) {
            return;
        }
        // At once when the channel has room, so a runtime that just bound
        // has it before its first request.
        if let Ok(permit) = sender.try_reserve() {
            self.send_update(owner, id, &binding, |command| permit.send(command));
            binding.pending.lock().unwrap().remove(&id);
            return;
        }
        let manager = Arc::downgrade(self);
        // One pending delivery per job. Reserve channel capacity before reading
        // its latest event, so backpressure coalesces superseded questions.
        tokio::spawn(async move {
            let permit = sender.reserve_owned().await;
            let mut pending = binding.pending.lock().unwrap();
            if let (Ok(permit), Some(manager)) = (permit, manager.upgrade()) {
                manager.send_update(owner, id, &binding, |command| {
                    permit.send(command);
                });
            }
            pending.remove(&id);
        });
    }

    /// Sends job `id`'s latest event to `owner`'s runtime with `send`, if
    /// `binding` is still the owner's and the event hasn't gone.
    fn send_update(
        &self,
        owner: Uuid,
        id: Uuid,
        binding: &RuntimeBinding,
        send: impl FnOnce(UserCommand),
    ) {
        let current_binding = self.runtimes.lock().unwrap().get(&owner).cloned();
        let current = current_binding
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(&current.pending, &binding.pending));
        if current && let Ok(job) = self.owned(owner, id) {
            let mut data = job.data.lock().unwrap();
            // A held job's events wait for its release.
            if data.last_event.is_some()
                && !data.record.held
                && let Ok(latest) = data.snapshot(&self.config, None, self.config.excerpt_bytes)
            {
                // A moved call's job says how the call ended. Sent once, so
                // it isn't kept.
                let content = match data.note.take() {
                    Some(note) => note,
                    None => format!(
                        "Terminal update:\n{}",
                        serde_json::to_string(&latest).expect("terminal snapshot serialization")
                    ),
                };
                send(UserCommand::InjectContext { content });
                // Sent, so a runtime the owner binds later (its next turn)
                // doesn't get it again.
                data.last_event = None;
            }
        }
    }

    fn owned(&self, owner: Uuid, id: Uuid) -> Result<Arc<Job>> {
        let job = self
            .jobs
            .lock()
            .unwrap()
            .get(&id)
            .cloned()
            .ok_or(TerminalError::NotOwned)?;
        if job.data.lock().unwrap().record.owner != owner {
            return Err(TerminalError::NotOwned);
        }
        Ok(job)
    }

    pub fn start(
        self: &Arc<Self>,
        context: &TaskContext<'_>,
        command: &str,
        options: StartOptions,
    ) -> Result<TerminalSnapshot> {
        self.start_job(context, command, options, None)
    }

    /// Starts a job, a monitor of its output lines with `monitor`.
    fn start_job(
        self: &Arc<Self>,
        context: &TaskContext<'_>,
        command: &str,
        options: StartOptions,
        monitor: Option<monitor::Watching>,
    ) -> Result<TerminalSnapshot> {
        if command.is_empty()
            || command.len() > 65_536
            || options.timeout.is_some_and(|timeout| {
                timeout.is_zero() || std::time::Instant::now().checked_add(timeout).is_none()
            })
        {
            return Err(TerminalError::Invalid(
                "empty/oversized command or zero timeout".into(),
            ));
        }
        self.check_command(command, context.current_working_directory)?;
        io::prepare_memory_limit_sync(&self.config);
        // Asked before the jobs' lock is taken, as WorkerLiveness may take its own locks.
        let standing = monitor
            .as_ref()
            .is_some_and(|watching| watching.record.lifetime == MonitorLifetime::Standing);
        let start_paused = standing && !self.workers_running(context.task_id);
        let mut jobs = self.jobs.lock().unwrap();
        if self.closing.load(std::sync::atomic::Ordering::Acquire) {
            return Err(TerminalError::Invalid(
                "terminal manager is shut down".into(),
            ));
        }
        if let Some(watching) = &monitor {
            monitor::check_room(&jobs, context.task_id, &watching.limits)?;
        }
        let id = Uuid::new_v4();
        let directory = self.config.directory.join(id.to_string());
        std::fs::create_dir(&directory)?;
        let label = options.label.clone().unwrap_or_else(|| command.to_string());
        let record = Record {
            job_id: id,
            owner: context.task_id,
            revision: 0,
            state: JobState::Running,
            input: None,
            exit_code: None,
            error: None,
            terminal: options.terminal,
            output_end: 0,
            log_truncated: false,
            held: options.held,
            tool_call_id: context.tool_call_id,
            label: Some(label.clone()),
            call: None,
            stopped_by_close: false,
            generation: self.generation,
            monitor: monitor.as_ref().map(|watching| watching.record.clone()),
        };
        let mut data = JobData::new(record);
        data.monitor = monitor.as_ref().map(|watching| {
            let mut arming = watching.arming.clone();
            arming.paused = start_paused;
            arming
        });
        let data = Arc::new(Mutex::new(data));
        let watch = monitor.map(|watching| watching.watch(id, label.clone(), context.task_id));
        let mut log = std::fs::File::create(directory.join("output.log"))?;
        let spawn_config = match &options.shell_args {
            Some(args) => TerminalConfig {
                shell_args: args.clone(),
                ..self.config.clone()
            },
            None => self.config.clone(),
        };
        let process = if start_paused {
            None
        } else {
            match io::spawn(
                &spawn_config,
                command,
                context.current_working_directory,
                options.terminal,
                &directory,
            ) {
                Ok(process) => Some(process),
                Err(error) => {
                    {
                        let mut data = data.lock().unwrap();
                        data.record.state = JobState::Failed;
                        data.record.error = Some(error.to_string());
                        persist(&self.config, &data.record)?;
                    }
                    jobs.insert(id, completed_job(data));
                    return Err(TerminalError::Invalid(format!(
                        "could not start job {id}: {error}"
                    )));
                }
            }
        };
        // ProcessGroup and Child guards clean up if persistence fails here.
        persist(&self.config, &data.lock().unwrap().record)?;
        let spawner = standing.then(|| runner::LineSpawner {
            config: spawn_config,
            command: command.to_string(),
            cwd: context.current_working_directory.to_path_buf(),
            terminal: options.terminal,
            directory,
        });
        let (controls, receiver) = mpsc::channel(16);
        let (cancel, cancellation) = watch::channel(false);
        let (changed, changes) = watch::channel(0);
        let (completed, done) = watch::channel(false);
        let snapshot =
            data.lock()
                .unwrap()
                .snapshot(&self.config, None, self.config.excerpt_bytes)?;
        jobs.insert(
            id,
            Arc::new(Job {
                data: data.clone(),
                working_directory: Some(context.current_working_directory.to_path_buf()),
                command: label,
                started: std::time::Instant::now(),
                controls,
                cancel,
                changes,
                done,
            }),
        );
        let weak = Arc::downgrade(self);
        let config = self.config.clone();
        let detector = self.detector.clone();
        let directory_lock = self._directory_lock.clone();
        tokio::spawn(async move {
            runner::run(
                weak,
                config,
                detector,
                data,
                process,
                spawner,
                &mut log,
                options,
                receiver,
                cancellation,
                changed,
                watch,
            )
            .await;
            drop(directory_lock);
            completed.send_replace(true);
        });
        Ok(snapshot)
    }

    pub fn status(&self, owner: Uuid, id: Uuid, after: Option<u64>) -> Result<TerminalSnapshot> {
        let job = self.owned(owner, id)?;
        job.data
            .lock()
            .unwrap()
            .snapshot(&self.config, after, self.config.excerpt_bytes)
    }

    pub async fn input(&self, owner: Uuid, id: Uuid, revision: u64, text: String) -> Result<()> {
        if text.is_empty() || text.len() > 4096 {
            return Err(TerminalError::Invalid(
                "input must contain 1–4096 bytes".into(),
            ));
        }
        let job = self.owned(owner, id)?;
        if job.data.lock().unwrap().record.state.is_terminal() {
            return Err(TerminalError::Finished);
        }
        // Input may be a command typed into a shell the job runs.
        if let Some(directory) = &job.working_directory {
            self.check_command(&text, directory)?;
        }
        let (response, answer) = oneshot::channel();
        job.controls
            .send(Control::Input {
                revision,
                text,
                response,
            })
            .await
            .map_err(|_| TerminalError::Finished)?;
        answer.await.map_err(|_| TerminalError::Finished)?
    }

    pub fn cancel(&self, owner: Uuid, id: Uuid) -> Result<()> {
        let job = self.owned(owner, id)?;
        {
            let mut data = job.data.lock().unwrap();
            // A job that is already ending wasn't stopped by its owner.
            if data.running() {
                data.stopped_by.get_or_insert(calls::StopCause::Owner);
            }
        }
        job.cancel.send_replace(true);
        Ok(())
    }

    /// Moves a held job (see [`StartOptions::held`]) to the background. It
    /// is listed, and its terminal updates go to its owner from now on,
    /// starting with an event it already has. A job that has finished
    /// stays held ([`TerminalError::Finished`]), as its host has its result.
    pub fn release(self: &Arc<Self>, owner: Uuid, id: Uuid) -> Result<TerminalSnapshot> {
        let job = self.owned(owner, id)?;
        let (snapshot, event) = {
            // Under the jobs' lock, as `close` checks them, so a job doesn't
            // move to the background while the host exits.
            let _jobs = self.jobs.lock().unwrap();
            let mut data = job.data.lock().unwrap();
            if data.record.state.is_terminal() {
                return Err(TerminalError::Finished);
            }
            if self.closing.load(std::sync::atomic::Ordering::Acquire) {
                return Err(TerminalError::Invalid(
                    "terminal manager is shut down".into(),
                ));
            }
            if data.record.held {
                let record = Record {
                    held: false,
                    ..data.record.clone()
                };
                persist(&self.config, &record)?;
                data.record.held = false;
            }
            (
                data.snapshot(&self.config, None, self.config.excerpt_bytes)?,
                data.last_event.clone(),
            )
        };
        if let Some(event) = event {
            self.deliver(owner, event);
        }
        Ok(snapshot)
    }

    /// The jobs that finish in the background (not held) from now on. A
    /// host can wake an idle agent for them.
    pub fn subscribe_finished(&self) -> tokio::sync::broadcast::Receiver<JobFinished> {
        self.finished.subscribe()
    }

    /// The jobs running in the background, of every owner, oldest first.
    /// These are what [`shutdown`](Self::shutdown) would stop, for a host to say so
    /// before it exits.
    pub fn background_jobs(&self) -> Vec<BackgroundJob> {
        background(&self.jobs.lock().unwrap())
    }

    /// Closes the manager for its host's exit, unless a job runs in the
    /// background that isn't one of `known` (those the host's user agreed
    /// to stop). In that case it stays open, and the jobs running in the background
    /// come back. Closed, it starts no job and moves none to the background
    /// ([`release`](Self::release)), so [`shutdown`](Self::shutdown) stops
    /// no background job the user didn't know of. The check and the closing
    /// are one step, so no job gets past it.
    pub fn close(&self, known: &[Uuid]) -> std::result::Result<(), Vec<BackgroundJob>> {
        let jobs = self.jobs.lock().unwrap();
        let running = background(&jobs);
        if running.iter().any(|job| !known.contains(&job.job_id)) {
            return Err(running);
        }
        self.closing
            .store(true, std::sync::atomic::Ordering::Release);
        Ok(())
    }

    /// Waits for a revision change, input request, or completion, for at
    /// most `duration`. The wait deadline does not terminate the process.
    /// `terminal_control wait` bounds its deadline by the agent's prompt cache.
    pub async fn wait(
        &self,
        owner: Uuid,
        id: Uuid,
        revision: u64,
        duration: Duration,
    ) -> Result<TerminalSnapshot> {
        // A duration too long for the clock has no end. The time counts from
        // here, before the job is looked up and its record locked.
        let deadline = tokio::time::Instant::now().checked_add(duration);
        Ok(self.wait_for_change(owner, id, revision, deadline).await?.0)
    }

    /// [`wait`](Self::wait) until `deadline` (none is no end), and whether it
    /// passed with the job unchanged. The deadline is a moment the caller
    /// fixed, so the time the lookup and the record's lock take comes out of
    /// the wait. Updates that leave the revision and state alone (part of an
    /// input declaration, say) don't end the wait or restart its time.
    pub(crate) async fn wait_for_change(
        &self,
        owner: Uuid,
        id: Uuid,
        revision: u64,
        deadline: Option<tokio::time::Instant>,
    ) -> Result<(TerminalSnapshot, bool)> {
        self.wait_until(owner, id, deadline, |record| {
            record.revision != revision || record.state.is_terminal()
        })
        .await
    }

    /// [`wait_for_change`](Self::wait_for_change) for the job's end or its
    /// request for input, whatever it prints meanwhile. A job that has ended
    /// or waits for input already returns at once.
    pub(crate) async fn wait_for_end(
        &self,
        owner: Uuid,
        id: Uuid,
        deadline: Option<tokio::time::Instant>,
    ) -> Result<(TerminalSnapshot, bool)> {
        self.wait_until(owner, id, deadline, |record| {
            record.state.is_terminal() || record.input.is_some()
        })
        .await
    }

    /// Waits until `done` holds for job `id`'s record, or `deadline` passes
    /// (none is no end), and whether it passed first. The record is checked
    /// at the start and at each of the job's changes.
    async fn wait_until(
        &self,
        owner: Uuid,
        id: Uuid,
        deadline: Option<tokio::time::Instant>,
        done: impl Fn(&Record) -> bool,
    ) -> Result<(TerminalSnapshot, bool)> {
        let job = self.owned(owner, id)?;
        let mut changes = job.changes.clone();
        changes.borrow_and_update();
        let mut timed_out = false;
        loop {
            let finished = done(&job.data.lock().unwrap().record);
            if finished {
                break;
            }
            let woke = match deadline {
                Some(deadline) => tokio::time::timeout_at(deadline, changes.changed()).await,
                None => Ok(changes.changed().await),
            };
            match woke {
                Ok(Ok(())) => {}
                // The job's notifier is gone, so nothing will change.
                Ok(Err(_)) => break,
                Err(_) => {
                    timed_out = true;
                    break;
                }
            }
        }
        Ok((self.status(owner, id, None)?, timed_out))
    }

    pub fn forget(&self, owner: Uuid, id: Uuid) -> Result<()> {
        let job = self.owned(owner, id)?;
        if !job.data.lock().unwrap().record.state.is_terminal() {
            return Err(TerminalError::Invalid(
                "cancel or finish a job before forgetting it".into(),
            ));
        }
        // Keep artifacts, and rename the manifest out of the active catalog.
        let directory = self.config.directory.join(id.to_string());
        std::fs::rename(directory.join("job.json"), directory.join("finished.json"))?;
        self.jobs.lock().unwrap().remove(&id);
        // A monitor's news that hadn't gone goes with it.
        self.drop_news(owner, id);
        Ok(())
    }

    /// Stops every job and refuses new starts, for a host about to exit.
    /// Waits up to 3 seconds for the jobs to end, and up to 4 for a moved
    /// call, which gets 3 seconds after its stop. The background jobs it
    /// stops are listed by [`interrupted_at_open`](Self::interrupted_at_open)
    /// when the directory is opened again, which works as soon as this
    /// returns. A job that is still ending then saves no record once a
    /// newer manager has opened the directory. Dropping the manager stops its
    /// jobs the same way, without waiting.
    pub async fn shutdown(&self) {
        self.closing
            .store(true, std::sync::atomic::Ordering::Release);
        let jobs = self
            .jobs
            .lock()
            .unwrap()
            .values()
            .cloned()
            .collect::<Vec<_>>();
        for job in &jobs {
            job.stop_for_close();
        }
        let started = tokio::time::Instant::now();
        for job in jobs {
            // A moved call has its grace after its stop, and its record
            // follows.
            let wait = if job.data.lock().unwrap().record.call.is_some() {
                calls::CALL_STOP_GRACE + Duration::from_secs(1)
            } else {
                Duration::from_secs(3)
            };
            let mut done = job.done.clone();
            let _ = tokio::time::timeout_at(started + wait, async {
                while !*done.borrow_and_update() {
                    if done.changed().await.is_err() {
                        break;
                    }
                }
            })
            .await;
        }
        // A job's task lets go of its clone of the lock only when it next
        // runs, which can be after the waits above ended. The directory
        // opens again now, and a late task saves no record once a newer
        // manager has opened it.
        let _ = self._directory_lock.unlock();
    }
}
impl Drop for TerminalManager {
    fn drop(&mut self) {
        for job in self.jobs.get_mut().unwrap().values() {
            job.stop_for_close();
        }
    }
}

impl Job {
    /// Stops the job as its manager closes. A job running in the
    /// background that no one stopped yet is recorded as stopped by the
    /// close, so the next open lists it.
    fn stop_for_close(&self) {
        {
            let mut data = self.data.lock().unwrap();
            if data.running() && !data.record.held && data.stopped_by.is_none() {
                data.record.stopped_by_close = true;
            }
        }
        self.cancel.send_replace(true);
    }
}

/// The jobs running in the background (not held) in `jobs`, oldest first.
fn background(jobs: &HashMap<Uuid, Arc<Job>>) -> Vec<BackgroundJob> {
    let mut running: Vec<BackgroundJob> = jobs
        .values()
        .filter_map(|job| {
            let data = job.data.lock().unwrap();
            // A job that is ending stops without anyone's agreement.
            (data.running() && !data.record.held).then(|| BackgroundJob {
                owner: data.record.owner,
                job_id: data.record.job_id,
                command: job.command.clone(),
                started: job.started,
            })
        })
        .collect();
    running.sort_by_key(|job| job.started);
    running
}

/// The file in the jobs directory that lists, one name per line after
/// `NO_RECORD_HEADER`, the folders found without a `job.json` at the last
/// open that changed the list. The directory is exclusive, so only an open
/// writes it. To bring a forgotten job back, rename its `finished.json` to
/// `job.json` and delete this file.
const NO_RECORD_FILE: &str = "no-record.index";
const NO_RECORD_HEADER: &str = "arko job folders without a record, version 1";

/// The latest open of each directory in this process, counted from 1. A
/// record made under an earlier open is no longer saved, because the newer
/// manager owns its job (see [`persist`]).
static OPENS: Mutex<BTreeMap<PathBuf, u64>> = Mutex::new(BTreeMap::new());

/// Saves the record, unless a newer open of the directory owns its job. That
/// is the case for a task that outlived its manager's
/// [`shutdown`](TerminalManager::shutdown) and ends after the directory
/// opened again. It must not replace what the new manager wrote.
fn persist(config: &TerminalConfig, record: &Record) -> Result<()> {
    let bytes = serde_json::to_vec(record)?;
    // Under the lock to the rename, so no open comes between the check and it.
    let opens = OPENS.lock().unwrap();
    if opens
        .get(&config.directory)
        .is_some_and(|open| *open > record.generation)
    {
        return Ok(());
    }
    let directory = config.directory.join(record.job_id.to_string());
    // A name of its own, so two writes of one record never share a file.
    static WRITES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let temporary = directory.join(format!(
        "job.json.{}.tmp",
        WRITES.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    replace_file(&temporary, &directory.join("job.json"), &bytes)?;
    Ok(())
}

/// Writes `bytes` to `temporary` and moves it over `target`. The temporary
/// file is gone afterwards, also when the write or the move fails.
fn replace_file(temporary: &Path, target: &Path, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::write(temporary, bytes)
        .and_then(|()| std::fs::rename(temporary, target))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(temporary);
        })
}

#[cfg(test)]
mod monitor_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod wait_tests;
