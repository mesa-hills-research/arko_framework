//! The workflow's record of its background subagents, their mailboxes, and
//! the drivers that run them.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use parking_lot::Mutex;
use tokio::sync::{broadcast, watch};
use uuid::Uuid;

use arko_agents::{AgentConfig, Holding, Task};

use super::{
    MailItem, MailKind, MailSender, PendingLaunch, StartCall, StartOutcome, StartRequest,
    SubagentEvent, SubagentEventKind, SubagentHook, SubagentRecord, SubagentState, SubagentsConfig,
    SubagentsSnapshot, UPDATE_MAX_MAIL_BYTES, WorkspaceRequest,
};
use crate::context::SharedContext;
use crate::error::WorkflowError;
use crate::persistence::PersistenceManager;
use crate::policy::AgentResume;
use crate::workflow::engine::{
    Recovery, StartOptions, drive_to_result, is_superseded, recorded_result, reopened_message,
};
use crate::workflow::result::{AgentResult, AgentRunStatus};
use crate::workflow::stop::{RunStopIntent, StopKind, StopRecord, StopRequest, WrapUp};

/// How long a subagent's question waits for its lead's answer.
const QUESTION_TIMEOUT: Duration = Duration::from_secs(60 * 60);

/// How long a stopped subagent gets to wrap up before it is cancelled.
const STOP_WRAP_UP: Duration = Duration::from_secs(120);

/// Why a subagent is stopped when its lead's conversation is cut back to
/// before the message that started it.
const CUT_BACK_REASON: &str = "its lead's conversation was cut back to before it started";

/// How many times in a row a subagent's `complete_task` is refused because
/// its own subagents still work. The next call is accepted, and the
/// subagents that still work are stopped with the run.
const MAX_COMPLETE_REFUSALS: u32 = 5;

/// What a subagent's run is told when it goes on because mail reached it
/// after it reported.
const MAIL_AFTER_REPORT: &str = "You have new mail since your report: it follows. Act on it, then call `complete_task` again with your updated report.";

/// Who a run may message, for `message_agent`.
enum Recipient {
    /// One of its own subagents.
    Subagent(SubagentRecord),
    /// Its lead (it is a subagent).
    Lead(Uuid),
    /// Another subagent of its lead, linked to it.
    Peer(SubagentRecord),
}

/// Who asked for the stop of a subagent, which decides what its lead is told.
#[derive(Clone)]
enum StopOrigin {
    /// The workflow's host.
    Host,
    /// The lead's `stop_agent`, with the reason it gave (maybe none).
    Caller(String),
    /// The subagent's own lead was stopped or ended, in these words (`its
    /// lead r1 was stopped`). A stop reaches the subagents of a run that
    /// stops, and the subagents of those.
    Lead(String),
}

/// A handle taken for a start that may still be refused. It is given back
/// when the claim is dropped, unless a later start has taken one since, so a
/// refused start doesn't use up a handle.
struct HandleClaim<'a> {
    board: &'a Board,
    number: u32,
}

impl HandleClaim<'_> {
    /// The start went through, so the handle stays taken.
    fn keep(self) {
        std::mem::forget(self);
    }
}

impl Drop for HandleClaim<'_> {
    fn drop(&mut self) {
        let mut state = self.board.state.lock();
        if state.last_handle == self.number {
            state.last_handle -= 1;
        }
    }
}

pub(crate) struct Board {
    config: Option<SubagentsConfig>,
    /// [`SubagentsConfig::max_failed_requests`], which the host may change
    /// while the workflow runs.
    max_failed_requests: Mutex<Option<u32>>,
    state: Mutex<SubagentsSnapshot>,
    /// Bumped at every change, for the waits.
    version: watch::Sender<u64>,
    events: broadcast::Sender<SubagentEvent>,
    /// The tasks driving the subagents running now.
    drivers: Mutex<HashMap<Uuid, tokio::task::AbortHandle>>,
    /// Where events are logged and checkpoints saved.
    persistence: Option<PersistenceManager>,
    workflow_run_id: Uuid,
    /// Where long mailbox items are saved whole.
    mail_dir: PathBuf,
    /// The configurations the host's hook prepared for runs that start.
    /// The hook runs once per start.
    prepared: Mutex<HashMap<Uuid, AgentConfig>>,
    /// Stops received after launch selection and before run registration.
    starting: Mutex<HashMap<Uuid, Option<(StopRequest, std::time::Instant)>>>,
    /// Why the runs stopped because their lead stopped or ended were
    /// stopped, in words, until they end.
    lead_stops: Mutex<HashMap<Uuid, String>>,
    /// The subagents that wait in `wait_for_agents` for subagents of their
    /// own that are still active, with the handles of those. They hold no
    /// place under [`SubagentsConfig::max_running`], since a lead that
    /// waits for the runs queued behind it would stop them from ever
    /// starting. Not saved.
    waiting: Mutex<HashMap<Uuid, Vec<String>>>,
    /// How many times in a row each subagent's `complete_task` was refused
    /// because its own subagents still work. Not saved.
    refusals: Mutex<HashMap<Uuid, u32>>,
    /// The agents of the runs the host's mail went to ([`Self::host_mail`]),
    /// for the news that wakes them. Not saved.
    host_runs: Mutex<HashMap<Uuid, String>>,
}

impl Board {
    /// The board of a workflow run. `restored` from its checkpoint, with
    /// the results it recorded (`results`). Records that were running are
    /// settled by the outcome their runs recorded.
    pub(crate) fn new(
        config: Option<SubagentsConfig>,
        restored: Option<SubagentsSnapshot>,
        results: &[AgentResult],
        workflow_run_id: Uuid,
        persistence: Option<PersistenceManager>,
    ) -> Self {
        let mail_dir = persistence.as_ref().map_or_else(
            || {
                std::env::temp_dir()
                    .join("arko-subagents")
                    .join(workflow_run_id.to_string())
            },
            |persistence| persistence.config().checkpoint_dir.join("subagents"),
        );
        let mut state = restored.unwrap_or_default();
        settle_restored(&mut state, results, config.as_ref());
        Self {
            max_failed_requests: Mutex::new(
                config
                    .as_ref()
                    .and_then(|config| config.max_failed_requests),
            ),
            config,
            state: Mutex::new(state),
            version: watch::Sender::new(0),
            events: broadcast::channel(1024).0,
            drivers: Mutex::new(HashMap::new()),
            persistence,
            workflow_run_id,
            mail_dir,
            prepared: Mutex::new(HashMap::new()),
            starting: Mutex::new(HashMap::new()),
            lead_stops: Mutex::new(HashMap::new()),
            waiting: Mutex::new(HashMap::new()),
            refusals: Mutex::new(HashMap::new()),
            host_runs: Mutex::new(HashMap::new()),
        }
    }

    pub(crate) fn config(&self) -> Option<&SubagentsConfig> {
        self.config.as_ref()
    }

    pub(crate) fn max_failed_requests(&self) -> Option<u32> {
        *self.max_failed_requests.lock()
    }

    pub(crate) fn set_max_failed_requests(&self, max: Option<u32>) {
        *self.max_failed_requests.lock() = max;
    }

    /// The state a checkpoint saves. `None` while there is nothing.
    pub(crate) fn snapshot(&self) -> Option<SubagentsSnapshot> {
        let state = self.state.lock();
        (*state != SubagentsSnapshot::default()).then(|| state.clone())
    }

    pub(crate) fn is_subagent(&self, run_id: Uuid) -> bool {
        self.state
            .lock()
            .runs
            .iter()
            .any(|run| run.run_id == run_id)
    }

    pub(crate) fn record(&self, run_id: Uuid) -> Option<SubagentRecord> {
        self.state
            .lock()
            .runs
            .iter()
            .find(|run| run.run_id == run_id)
            .cloned()
    }

    pub(crate) fn records(&self) -> Vec<SubagentRecord> {
        self.state.lock().runs.clone()
    }

    pub(crate) fn subscribe(&self) -> broadcast::Receiver<SubagentEvent> {
        self.events.subscribe()
    }

    /// The mailbox items for run `to` it hasn't received.
    pub(crate) fn pending(&self, to: Uuid) -> Vec<MailItem> {
        self.state
            .lock()
            .mail
            .iter()
            .filter(|item| item.to == to && item.delivered_at.is_none())
            .cloned()
            .collect()
    }

    /// Takes the mailbox items for run `to` it hasn't received out of the
    /// mailbox. The host delivers them its own way.
    pub(crate) fn take(&self, ctx: &Arc<SharedContext>, to: Uuid) -> Vec<MailItem> {
        let taken = {
            let mut state = self.state.lock();
            let now = Utc::now();
            let mut taken = Vec::new();
            state.mail.retain(|item| {
                if item.to == to && item.delivered_at.is_none() {
                    let mut item = item.clone();
                    item.delivered_at = Some(now);
                    taken.push(item);
                    false
                } else {
                    true
                }
            });
            taken
        };
        if !taken.is_empty() {
            self.delivered(to, &taken);
            self.save_soon(ctx);
        }
        taken
    }

    /// The subagents that run, or wait to run.
    pub(crate) fn active(&self) -> Vec<SubagentRecord> {
        self.state
            .lock()
            .runs
            .iter()
            .filter(|run| run.state.is_active())
            .cloned()
            .collect()
    }

    /// Run `from`'s subagents become run `to`'s, with the mail for `from`
    /// it hasn't received.
    pub(crate) fn transfer(&self, from: Uuid, to: Uuid) -> usize {
        let moved = {
            let mut state = self.state.lock();
            let mut moved = 0;
            for run in &mut state.runs {
                if run.caller_run_id == from {
                    run.caller_run_id = to;
                    moved += 1;
                }
            }
            for item in &mut state.mail {
                if item.to == from && item.delivered_at.is_none() {
                    item.to = to;
                }
            }
            moved
        };
        self.bump();
        moved
    }

    /// Aborts the drivers of the subagents running (the workflow is
    /// dropped).
    pub(crate) fn abort_all(&self) {
        for (_, driver) in self.drivers.lock().drain() {
            driver.abort();
        }
    }

    pub(crate) fn bump(&self) {
        self.version
            .send_modify(|version| *version = version.wrapping_add(1));
    }

    /// Whether any run `caller` started is queued or running.
    pub(crate) fn has_active_workers(&self, caller: Uuid) -> bool {
        self.state
            .lock()
            .runs
            .iter()
            .any(|run| run.caller_run_id == caller && run.state.is_active())
    }

    /// What changes at every change of the board's runs and mail.
    pub(crate) fn changes(&self) -> watch::Receiver<u64> {
        self.version.subscribe()
    }

    fn emit(&self, record: &SubagentRecord, kind: SubagentEventKind) {
        self.send_event(SubagentEvent {
            timestamp: Utc::now(),
            workflow_run_id: self.workflow_run_id,
            run_id: record.run_id,
            handle: record.handle.clone(),
            agent_name: record.agent.clone(),
            caller_run_id: record.caller_run_id,
            caller_agent: record.caller_agent.clone(),
            kind,
        });
    }

    fn send_event(&self, event: SubagentEvent) {
        if let Some(persistence) = &self.persistence {
            persistence.append_subagent_event(&event);
        }
        let _ = self.events.send(event);
    }

    /// Reports that `items` reached run `to`.
    fn delivered(&self, to: Uuid, items: &[MailItem]) {
        if items.is_empty() {
            return;
        }
        let about = {
            let state = self.state.lock();
            about_record(&state, items[0].from, to)
        };
        if let Some(record) = about {
            self.emit(
                &record,
                SubagentEventKind::Delivered {
                    to,
                    mail_ids: items.iter().map(|item| item.id).collect(),
                },
            );
        }
        self.bump();
    }

    /// Saves the change soon, as [`save`] does.
    fn save_soon(&self, ctx: &Arc<SharedContext>) {
        if ctx.persistence.is_none() {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let ctx = ctx.clone();
        runtime.spawn(async move {
            if let Err(error) = save(&ctx, false).await {
                log::warn!(
                    "Workflow '{}': could not save the subagents' state: {error}",
                    ctx.workflow_name
                );
            }
        });
    }

    // ----- the mailbox -----

    /// Adds an item to run `to`'s mailbox (a long body is saved whole in a
    /// file too).
    fn add_mail(
        &self,
        state: &mut SubagentsSnapshot,
        to: Uuid,
        from: MailSender,
        kind: MailKind,
        heading: String,
        body: String,
    ) -> MailItem {
        state.last_mail += 1;
        let id = state.last_mail;
        let file = (body.trim().len() > super::MAX_MAIL_BYTES)
            .then(|| self.save_mail(id, &heading, &body))
            .flatten();
        // Mail from a subagent its lead's conversation no longer started
        // is set aside, not given.
        let withheld = matches!(from, MailSender::Run(sender) if state
            .runs
            .iter()
            .any(|record| record.run_id == sender && record.detached && record.caller_run_id == to));
        let now = Utc::now();
        let item = MailItem {
            id,
            to,
            from,
            kind,
            heading,
            body,
            at: now,
            delivered_at: withheld.then_some(now),
            file,
            resent: false,
            withheld,
        };
        state.mail.push(item.clone());
        item
    }

    /// Puts the host's `body` under `heading` in the mailbox of run `to`,
    /// of agent `agent`, which wakes it as a report does (whether or not
    /// subagents are on). A run the host drives that isn't running gets
    /// `NewsWaiting`, about itself when no subagent is involved.
    pub(crate) fn host_mail(
        &self,
        ctx: &Arc<SharedContext>,
        to: Uuid,
        agent: &str,
        heading: String,
        body: String,
    ) -> MailItem {
        self.host_runs.lock().insert(to, agent.to_string());
        let item = {
            let mut state = self.state.lock();
            self.add_mail(
                &mut state,
                to,
                MailSender::Host,
                MailKind::Message,
                heading,
                body.trim().to_string(),
            )
        };
        self.posted(ctx, &item);
        item
    }

    fn save_mail(&self, id: u64, heading: &str, body: &str) -> Option<PathBuf> {
        let file = self.mail_dir.join(format!("mail-{id}.md"));
        let saved = std::fs::create_dir_all(&self.mail_dir)
            .and_then(|()| std::fs::write(&file, format!("{heading}\n\n{}\n", body.trim())));
        match saved {
            Ok(()) => Some(file),
            Err(error) => {
                log::warn!(
                    "Could not save subagent mail {id} in {}: {error}",
                    file.display()
                );
                None
            }
        }
    }

    /// After `item` was added, the waits are woken, and a recipient that
    /// isn't running gets it as its kind says (see [`Self::wake`]).
    fn posted(&self, ctx: &Arc<SharedContext>, item: &MailItem) {
        self.bump();
        if item.kind.wakes() {
            self.wake(ctx, item.to);
        }
        self.save_soon(ctx);
    }

    /// Run `to` has mail that wakes it, unless it runs (it gets the mail at
    /// its next turn boundary, or its wait returns it), a subagent that
    /// finished, or that its lead's message restarts, goes on, and a run
    /// the host drives gets `NewsWaiting`.
    fn wake(&self, ctx: &Arc<SharedContext>, to: Uuid) {
        if ctx.registry.is_running(to) {
            return;
        }
        let (record, pending) = {
            let state = self.state.lock();
            let pending = state
                .mail
                .iter()
                .filter(|item| item.to == to && item.delivered_at.is_none() && item.kind.wakes())
                .cloned()
                .collect::<Vec<_>>();
            (
                state.runs.iter().find(|run| run.run_id == to).cloned(),
                pending,
            )
        };
        if pending.is_empty() {
            return;
        }
        match record {
            Some(record) => {
                let from_lead = pending
                    .iter()
                    .any(|item| item.from == MailSender::Run(record.caller_run_id));
                let goes_on = match record.state {
                    SubagentState::Finished => true,
                    SubagentState::Stopped | SubagentState::Interrupted | SubagentState::Failed => {
                        from_lead
                    }
                    _ => false,
                };
                if goes_on {
                    self.launch(
                        ctx,
                        to,
                        PendingLaunch::Resume {
                            message: String::new(),
                        },
                    );
                }
            }
            None => {
                let about = {
                    let state = self.state.lock();
                    pending
                        .last()
                        .and_then(|item| about_record(&state, item.from, to))
                };
                let kind = SubagentEventKind::NewsWaiting {
                    mail_ids: pending.iter().map(|item| item.id).collect(),
                };
                if let Some(record) = about {
                    self.emit(&record, kind);
                } else if let Some(agent) = self.host_runs.lock().get(&to).cloned() {
                    // The host's own mail to a run no subagent concerns.
                    // The news is about the run itself.
                    self.send_event(SubagentEvent {
                        timestamp: Utc::now(),
                        workflow_run_id: self.workflow_run_id,
                        run_id: to,
                        handle: String::new(),
                        agent_name: agent.clone(),
                        caller_run_id: to,
                        caller_agent: agent,
                        kind,
                    });
                }
            }
        }
    }

    /// Whether run `task_id` has mail that wakes it (every kind but a copy)
    /// that it hasn't received, which its next [`update`](Self::update)
    /// gives. Asking changes nothing.
    pub(crate) fn has_waking_mail(&self, task_id: Uuid) -> bool {
        self.state
            .lock()
            .mail
            .iter()
            .any(|item| item.to == task_id && item.delivered_at.is_none() && item.kind.wakes())
    }

    /// The mail for run `task_id`'s next turn boundary, oldest first, as
    /// much as fits ([`UPDATE_MAX_MAIL_BYTES`]), with the items' ids
    /// (`mail:<id>`). It counts as delivered.
    pub(crate) fn update(&self, task_id: Uuid) -> Option<(String, Vec<String>)> {
        let (text, taken) = {
            let mut state = self.state.lock();
            let indices = state
                .mail
                .iter()
                .enumerate()
                .filter(|(_, item)| item.to == task_id && item.delivered_at.is_none())
                .map(|(index, _)| index)
                .collect::<Vec<_>>();
            if indices.is_empty() {
                return None;
            }
            let now = Utc::now();
            let mut bytes = 0;
            let mut parts = Vec::new();
            let mut taken = Vec::new();
            for &index in &indices {
                let excerpt = state.mail[index].excerpt();
                if !parts.is_empty() && bytes + excerpt.len() > UPDATE_MAX_MAIL_BYTES {
                    break;
                }
                bytes += excerpt.len();
                parts.push(format!("- {excerpt}"));
                state.mail[index].delivered_at = Some(now);
                taken.push(state.mail[index].clone());
            }
            let more = indices.len() - taken.len();
            let intro = if taken.len() == 1 {
                "New mail from the agent runs you work with."
            } else {
                "New mail from the agent runs you work with, oldest first."
            };
            let mut text = format!(
                "{intro} Reply with message_agent; wait_for_agents waits for more.\n{}",
                parts.join("\n")
            );
            match more {
                0 => {}
                1 => text.push_str("\n- (1 more item follows at your next turn.)"),
                more => text.push_str(&format!(
                    "\n- ({more} more items follow at your next turn.)"
                )),
            }
            (text, taken)
        };
        let ids = taken
            .iter()
            .map(|item| format!("mail:{}", item.id))
            .collect();
        self.delivered(task_id, &taken);
        Some((text, ids))
    }

    /// Run `task.id` ended as `task`. The mail it was given that its task
    /// holds leaves the mailbox, and the mail its task doesn't hold (given
    /// as it ended, or after its last save) is given again, except mail
    /// withheld from it. A run the host drives with mail waiting gets
    /// `NewsWaiting`.
    pub(crate) fn settle_run(&self, ctx: &Arc<SharedContext>, task: &Task) {
        let delivered = {
            let state = self.state.lock();
            state
                .mail
                .iter()
                .filter(|item| item.to == task.id && item.delivered_at.is_some() && !item.withheld)
                .cloned()
                .collect::<Vec<_>>()
        };
        if delivered.is_empty() && self.pending(task.id).is_empty() {
            return;
        }
        // Searched outside the lock because a conversation can be long.
        let held = delivered
            .iter()
            .filter(|item| task_holds(task, item))
            .map(|item| item.id)
            .collect::<Vec<_>>();
        {
            let mut state = self.state.lock();
            state.mail.retain_mut(|item| {
                if item.to != task.id || item.delivered_at.is_none() || item.withheld {
                    return true;
                }
                if held.contains(&item.id) {
                    return false;
                }
                item.delivered_at = None;
                item.resent = true;
                true
            });
        }
        self.bump();
        // A subagent's driver continues it.
        if !self.is_subagent(task.id) {
            self.wake(ctx, task.id);
        }
    }

    /// Run `task.id` was cut back (`ContinueOptions::cut_back_to`). The
    /// subagents it started in the `removed` messages belong to a timeline
    /// the conversation abandoned. They are detached, and their mail (given
    /// or not, and any still to come) is withheld, kept in the records for
    /// the host to show. Those it started in the messages it keeps, or in a
    /// conversation a handover replaced, stay. The mail of the subagents it
    /// still started that the removed messages held is given again. A
    /// detached subagent that still runs or waits for a place is stopped,
    /// with its own subagents, since no one reads its report.
    pub(crate) fn cut_back(
        &self,
        ctx: &Arc<SharedContext>,
        task: &Task,
        removed: &[arko_ai::Message],
    ) {
        let mut state = self.state.lock();
        let mut detached = Vec::new();
        for record in &mut state.runs {
            if record.caller_run_id == task.id
                && !record.detached
                && holds_start(removed, &record.handle)
            {
                record.detached = true;
                detached.push((record.run_id, record.state.is_active()));
            }
        }
        let detached_ids = detached.iter().map(|(id, _)| *id).collect::<Vec<_>>();
        let now = Utc::now();
        for item in &mut state.mail {
            if item.to != task.id || item.withheld {
                continue;
            }
            if matches!(item.from, MailSender::Run(sender) if detached_ids.contains(&sender)) {
                item.withheld = true;
                item.delivered_at.get_or_insert(now);
            } else if item.delivered_at.is_some() && !task_holds(task, item) {
                item.delivered_at = None;
            }
        }
        drop(state);
        self.bump();
        let request = StopRequest::operator(CUT_BACK_REASON).wrap_up(STOP_WRAP_UP);
        for (run_id, active) in detached {
            if active {
                let origin = StopOrigin::Lead(CUT_BACK_REASON.to_string());
                self.request_stop(ctx, run_id, request.clone(), origin);
            }
        }
    }

    /// Run `task.id` is recovered from its task as last saved, which may
    /// lack mail it was given after that save, and that mail is given again.
    pub(crate) fn recovered(&self, task: &Task) {
        let delivered = {
            let state = self.state.lock();
            state
                .mail
                .iter()
                .filter(|item| item.to == task.id && item.delivered_at.is_some() && !item.withheld)
                .cloned()
                .collect::<Vec<_>>()
        };
        let missing = delivered
            .iter()
            .filter(|item| !task_holds(task, item))
            .map(|item| item.id)
            .collect::<Vec<_>>();
        if missing.is_empty() {
            return;
        }
        let mut state = self.state.lock();
        for item in &mut state.mail {
            if missing.contains(&item.id) {
                item.delivered_at = None;
            }
        }
    }

    // ----- starting and running -----

    /// Starts a subagent for caller run `caller` (of `caller_agent`, at
    /// `caller_depth`, working in `caller_dir`), returning the tool's result, or why
    /// it can't.
    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn start(
        &self,
        ctx: &Arc<SharedContext>,
        caller: Uuid,
        caller_agent: &str,
        caller_depth: u32,
        caller_dir: &Path,
        agent: &str,
        task: &str,
        workspace: Option<&str>,
        isolated: bool,
        peers: Option<&str>,
        group: Option<&str>,
        parameters: BTreeMap<String, serde_json::Value>,
    ) -> Result<String, String> {
        self.start_with_call(
            ctx,
            caller,
            caller_agent,
            caller_depth,
            caller_dir,
            agent,
            task,
            workspace,
            isolated,
            peers,
            group,
            parameters,
            &StartCall::default(),
        )
        .await
    }

    /// [`start`](Self::start) with `call`, the live `start_agent` call's
    /// identifiers and signals for [`SubagentHook::prepare_start`].
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn start_with_call(
        &self,
        ctx: &Arc<SharedContext>,
        caller: Uuid,
        caller_agent: &str,
        caller_depth: u32,
        caller_dir: &Path,
        agent: &str,
        task: &str,
        workspace: Option<&str>,
        isolated: bool,
        peers: Option<&str>,
        group: Option<&str>,
        parameters: BTreeMap<String, serde_json::Value>,
        call: &StartCall,
    ) -> Result<String, String> {
        let config = self.config.as_ref().ok_or("subagents are off")?;
        let task = task.trim();
        if task.is_empty() {
            return Err("give the agent a task".to_string());
        }
        ctx.run_control
            .check_admission(false)
            .map_err(|_| "the workflow is stopping, so no agent run starts".to_string())?;
        if !self.offers_start_tools(caller) {
            return Err(
                "You can't start agent runs. Do the work yourself, or tell your lead what you need with message_agent."
                    .to_string(),
            );
        }
        if ctx.run_control.is_run_stopping(caller) {
            return Err(
                "your run is being stopped, so it can't start agent runs; save your progress and call complete_task"
                    .to_string(),
            );
        }
        let (peer_ids, all_peers) = match peers.map(str::trim).filter(|text| !text.is_empty()) {
            None => (Vec::new(), false),
            Some(_) if !config.peer_messages => {
                return Err("messages between agent runs are off in this workflow".to_string());
            }
            Some(text) if text.eq_ignore_ascii_case("all") => (Vec::new(), true),
            Some(text) => {
                let state = self.state.lock();
                let mut ids = Vec::new();
                for id in split_ids(text) {
                    let run = find(&state, &id)
                        .filter(|run| run.caller_run_id == caller)
                        .ok_or_else(|| {
                            format!(
                                "{id} is not one of your agent runs (yet). Start it first and link them with link_agents, or start both with the same group"
                            )
                        })?;
                    ids.push(run.run_id);
                }
                (ids, false)
            }
        };
        let group = match group.map(str::trim).filter(|text| !text.is_empty()) {
            Some(_) if !config.peer_messages => {
                return Err("messages between agent runs are off in this workflow".to_string());
            }
            group => group.map(str::to_string),
        };
        let run_id = Uuid::new_v4();
        let (handle, claim) = {
            let mut state = self.state.lock();
            state.last_handle += 1;
            (
                format!("r{}", state.last_handle),
                HandleClaim {
                    board: self,
                    number: state.last_handle,
                },
            )
        };
        let now = Utc::now();
        let mut record = SubagentRecord {
            run_id,
            handle: handle.clone(),
            agent: agent.to_string(),
            caller_run_id: caller,
            caller_agent: caller_agent.to_string(),
            depth: caller_depth + 1,
            task: task.to_string(),
            workspace: caller_dir.to_path_buf(),
            isolated: None,
            parameters,
            peers: peer_ids,
            all_peers,
            group: group.clone(),
            state: SubagentState::Queued,
            created: now,
            since: now,
            report: None,
            error: None,
            pending: None,
            stopped_by_caller: None,
            stop_requested: None,
            asking: false,
            detached: false,
        };
        // The host's changes are checked before a workspace is made for the
        // run, or the run is recorded.
        let prepared = match self.prepare_start_config(ctx, &record, call).await? {
            PreparedStart::Ready(config) => *config,
            PreparedStart::NotStarted(message) => return Ok(message),
        };
        let base = match workspace.map(str::trim).filter(|w| !w.is_empty()) {
            Some(path) => {
                let resolved = crate::workflow::options::run_workspace(caller_dir, Path::new(path))
                    .map_err(|error| error.to_string())?;
                // Judged as the agents' path check judges a path, so a link
                // inside the caller's directory can't lead the run outside.
                if !config.workspaces_anywhere {
                    match arko_agents::utils::is_path_in_workspace(path, caller_dir) {
                        Ok(true) => {}
                        Ok(false) => {
                            return Err(format!(
                                "the workspace must be inside your working directory {}",
                                caller_dir.display()
                            ));
                        }
                        Err(error) => {
                            return Err(format!(
                                "the workspace must be inside your working directory {} ({error})",
                                caller_dir.display()
                            ));
                        }
                    }
                }
                resolved
            }
            None => caller_dir.to_path_buf(),
        };
        let (workspace, isolated) = if isolated {
            let provider = config
                .workspace_provider
                .as_ref()
                .ok_or("isolated workspaces are not available in this workflow")?;
            let request = WorkspaceRequest {
                workflow_run_id: ctx.workflow_run_id,
                run_id,
                handle: handle.clone(),
                agent: agent.to_string(),
                caller_run_id: caller,
                base,
            };
            let created = provider.create(&request).await?;
            if !created.path.is_dir() {
                let _ = provider.remove(&created).await;
                return Err(format!(
                    "the isolated workspace {} doesn't exist",
                    created.path.display()
                ));
            }
            (created.path.clone(), Some(created))
        } else {
            (base, None)
        };
        record.workspace = workspace.clone();
        record.isolated = isolated.clone();
        self.prepared.lock().insert(run_id, prepared);
        claim.keep();
        // Linked with the runs already in its group as it is recorded, so
        // that runs started at the same time all find each other.
        let (joined, mates) = {
            let mut state = self.state.lock();
            let mut joined = Vec::new();
            let mut handles = Vec::new();
            if let Some(group) = &group {
                let mates: Vec<Uuid> = state
                    .runs
                    .iter()
                    .filter(|run| run.caller_run_id == caller && run.group.as_ref() == Some(group))
                    .map(|run| run.run_id)
                    .collect();
                for mate in &mates {
                    if let Some(run) = state.runs.iter().find(|run| run.run_id == *mate) {
                        handles.push(run.handle.clone());
                    }
                    if !record.peers.contains(mate) {
                        record.peers.push(*mate);
                    }
                    if let Some(run) = state.runs.iter_mut().find(|run| run.run_id == *mate)
                        && !run.peers.contains(&run_id)
                    {
                        run.peers.push(run_id);
                    }
                    // Those queued or at work (even one launched a moment
                    // ago, whose prompt was written without the newcomer)
                    // hear of it at their next step. One that ended learns
                    // the id from the newcomer's first message.
                    if state
                        .runs
                        .iter()
                        .any(|run| run.run_id == *mate && run.state.is_active())
                    {
                        joined.push(self.add_mail(
                            &mut state,
                            *mate,
                            MailSender::Host,
                            MailKind::Message,
                            format!("{handle} (agent `{agent}`) joined your group `{group}`."),
                            format!(
                                "You may message each other. message_agent with to \"{handle}\" reaches it."
                            ),
                        ));
                    }
                }
            }
            state.runs.push(record.clone());
            (joined, handles)
        };
        for item in &joined {
            self.posted(ctx, item);
        }
        let prompt = subagent_prompt(self, config, self.workflow_run_id, &record);
        self.launch(ctx, run_id, PendingLaunch::Start { prompt });
        let latest = self.record(run_id).unwrap_or(record);
        let queued = latest.state == SubagentState::Queued;
        let place = match &isolated {
            Some(isolated) => match &isolated.branch {
                Some(branch) => format!(
                    " in an isolated workspace, {} (branch `{branch}`)",
                    isolated.path.display()
                ),
                None => format!(" in an isolated workspace, {}", isolated.path.display()),
            },
            None if workspace != caller_dir => format!(" in {}", workspace.display()),
            None => String::new(),
        };
        let start = if queued {
            format!(
                "Queued {handle} (agent `{agent}`){place}: {} agent runs are running, the most this workflow allows, so it starts when one ends.",
                config.max_running.map_or(0, |max| max.get())
            )
        } else {
            format!("Started {handle} (agent `{agent}`){place}.")
        };
        let described = describe(config, &latest)
            .map(|text| format!("\n{text}"))
            .unwrap_or_default();
        let grouped = match (&group, mates.as_slice()) {
            (Some(group), []) => format!(" It's the first in group `{group}`."),
            (Some(group), mates) => format!(
                " It's in group `{group}` with {}, and they may message each other.",
                mates.join(", ")
            ),
            (None, _) => String::new(),
        };
        Ok(format!(
            "{start}{grouped} It works while you go on, and its report reaches you when it finishes (wait_for_agents waits for it). message_agent with to \"{handle}\" sends it a message.{described}"
        ))
    }

    /// The configuration `record`'s run starts with, its agent's, as the
    /// host's hook changes it synchronously (for resume, relaunch and
    /// handover).
    pub(crate) fn prepared_config(
        &self,
        ctx: &SharedContext,
        record: &SubagentRecord,
    ) -> Result<AgentConfig, String> {
        let mut config = ctx
            .registered_config(&record.agent)
            .ok_or_else(|| format!("there is no agent `{}`", record.agent))?;
        if let Some(hook) = self.config.as_ref().and_then(|config| config.hook.as_ref()) {
            hook.prepare(&start_request(self.workflow_run_id, record), &mut config)?;
        }
        Ok(config)
    }

    /// The configuration `record`'s run starts with for a live `start_agent`
    /// call (`call`), letting [`SubagentHook::prepare_start`] wait
    /// asynchronously and return [`StartOutcome::NotStarted`].
    async fn prepare_start_config(
        &self,
        ctx: &SharedContext,
        record: &SubagentRecord,
        call: &StartCall,
    ) -> Result<PreparedStart, String> {
        let mut config = ctx
            .registered_config(&record.agent)
            .ok_or_else(|| format!("there is no agent `{}`", record.agent))?;
        if let Some(hook) = self.config.as_ref().and_then(|config| config.hook.as_ref()) {
            match hook
                .prepare_start(
                    &start_request(self.workflow_run_id, record),
                    &mut config,
                    call,
                )
                .await?
            {
                StartOutcome::Start => {}
                StartOutcome::NotStarted(message) => return Ok(PreparedStart::NotStarted(message)),
            }
        }
        Ok(PreparedStart::Ready(Box::new(config)))
    }

    /// How many subagents hold a place under
    /// [`SubagentsConfig::max_running`], those running, except the ones that
    /// wait for subagents of their own.
    fn places_taken(&self, state: &SubagentsSnapshot) -> usize {
        let waiting = self.waiting.lock();
        state
            .runs
            .iter()
            .filter(|run| run.state == SubagentState::Running && !waiting.contains_key(&run.run_id))
            .count()
    }

    /// Launches run `run_id` (`launch` says how), or queues it while
    /// [`SubagentsConfig::max_running`] runs are running, and returns
    /// whether it did. A closed run stays closed.
    fn launch(&self, ctx: &Arc<SharedContext>, run_id: Uuid, launch: PendingLaunch) -> bool {
        self.launch_if(ctx, run_id, launch, false)
    }

    fn launch_if(
        &self,
        ctx: &Arc<SharedContext>,
        run_id: Uuid,
        launch: PendingLaunch,
        queued_only: bool,
    ) -> bool {
        let max = self.config.as_ref().and_then(|config| config.max_running);
        let resumed = matches!(launch, PendingLaunch::Resume { .. });
        let (record, started) = {
            let mut state = self.state.lock();
            let running = self.places_taken(&state);
            let Some(record) = state.runs.iter_mut().find(|run| run.run_id == run_id) else {
                return false;
            };
            if record.state == SubagentState::Running
                || (queued_only && record.state != SubagentState::Queued)
            {
                return false;
            }
            let has_place = max.is_none_or(|max| running < max.get());
            let runtime = tokio::runtime::Handle::try_current().ok();
            let starts = has_place && runtime.is_some();
            let next = if starts {
                SubagentState::Running
            } else {
                SubagentState::Queued
            };
            // A closed run stays closed.
            if !move_to(record, next) {
                return false;
            }
            record.stopped_by_caller = None;
            record.stop_requested = None;
            record.error = None;
            if starts {
                record.pending = None;
                self.starting.lock().insert(run_id, None);
                (record.clone(), runtime)
            } else {
                record.pending = Some(launch.clone());
                (record.clone(), None)
            }
        };
        self.bump();
        let Some(runtime) = started else {
            self.emit(&record, SubagentEventKind::Queued);
            self.save_soon(ctx);
            return true;
        };
        self.emit(
            &record,
            if resumed {
                SubagentEventKind::Resumed
            } else {
                SubagentEventKind::Started
            },
        );
        let driver = runtime.spawn(drive(ctx.clone(), run_id, launch));
        self.drivers.lock().insert(run_id, driver.abort_handle());
        true
    }

    /// Starts the queued runs that have a place now, oldest first.
    fn start_queued(&self, ctx: &Arc<SharedContext>) {
        loop {
            let next = {
                let state = self.state.lock();
                let running = self.places_taken(&state);
                let max = self.config.as_ref().and_then(|config| config.max_running);
                if max.is_some_and(|max| running >= max.get()) {
                    return;
                }
                state
                    .runs
                    .iter()
                    .filter(|run| run.state == SubagentState::Queued && run.pending.is_some())
                    .min_by_key(|run| run.since)
                    .map(|run| (run.run_id, run.pending.clone().unwrap()))
            };
            let Some((run_id, launch)) = next else {
                return;
            };
            if ctx.run_control.check_admission(false).is_err() {
                return;
            }
            self.launch_if(ctx, run_id, launch, true);
            if self
                .record(run_id)
                .is_some_and(|record| record.state == SubagentState::Queued)
            {
                return;
            }
        }
    }

    /// Run `run_id` ended with `outcome`. Its record says how, its lead gets
    /// the news, and a queued run takes its place.
    async fn ended(
        &self,
        ctx: &Arc<SharedContext>,
        run_id: Uuid,
        outcome: Result<AgentResult, WorkflowError>,
    ) {
        self.starting.lock().remove(&run_id);
        self.drivers.lock().remove(&run_id);
        let lead_stop = self.lead_stops.lock().get(&run_id).cloned();
        self.refusals.lock().remove(&run_id);
        let Some(record) = self.record(run_id) else {
            return;
        };
        let result = match &outcome {
            Ok(result) => Some(result.clone()),
            Err(_) => recorded_result(ctx, run_id),
        };
        let workflow_stopped = ctx.run_control.error().is_some();
        // The kind of the stop that ended it, which its subagents' stop
        // keeps. Read before the record is settled and forgets its stop.
        let stop_kind = result
            .as_ref()
            .and_then(|result| result.stopped_by.as_ref())
            .or(record.stop_requested.as_ref())
            .map_or(StopKind::Operator, |stop| stop.kind);
        let handle = &record.handle;
        let agent = &record.agent;
        // Its subagents are stopped when it ends (below), and its news says so.
        let stops_workers = !workflow_stopped && !ctx.run_control.is_wrapping_up();
        let (state, kind, heading, body, event) = match &outcome {
            Ok(result)
                if result.status == AgentRunStatus::Completed
                    && result.stopped_by.is_none()
                    && record.stop_requested.is_none() =>
            {
                // Mail that came as it finished, so it goes on, and reports again.
                if !workflow_stopped && self.pending(run_id).iter().any(|item| item.kind.wakes()) {
                    let launch = PendingLaunch::Resume {
                        message: String::new(),
                    };
                    {
                        let mut state = self.state.lock();
                        if let Some(record) = state.runs.iter_mut().find(|run| run.run_id == run_id)
                        {
                            settle_record(
                                record,
                                SubagentState::Queued,
                                Some(result.summary.clone()),
                                None,
                            );
                            record.pending = Some(launch.clone());
                        }
                    }
                    self.lead_stops.lock().remove(&run_id);
                    self.bump();
                    self.launch_if(ctx, run_id, launch, true);
                    self.start_queued(ctx);
                    return;
                }
                // It may finish with subagents that still work, such as when
                // it was refused too many times. They are stopped with it.
                let working = self
                    .active_workers_of(run_id)
                    .into_iter()
                    .map(|worker| worker.handle)
                    .collect::<Vec<_>>();
                let body = match working.as_slice() {
                    [] => result.summary.clone(),
                    [one] => format!(
                        "{}\n\nIt finished while {one} was still working, so {one} was stopped.",
                        result.summary
                    ),
                    many => format!(
                        "{}\n\nIt finished while {} were still working, so they were stopped.",
                        result.summary,
                        handles_in_words(many)
                    ),
                };
                (
                    SubagentState::Finished,
                    MailKind::Report,
                    format!("{handle} (agent `{agent}`) finished. Its report:"),
                    body,
                    SubagentEventKind::Finished {
                        summary: result.summary.clone(),
                    },
                )
            }
            _ => {
                let stop = result
                    .as_ref()
                    .and_then(|result| result.stopped_by.clone())
                    .or_else(|| record.stop_requested.clone());
                let stopped = stop.is_some()
                    || matches!(&outcome, Err(WorkflowError::AgentStopped { .. }))
                    || workflow_stopped;
                if stopped {
                    let reason = stop
                        .as_ref()
                        .map(|stop| stop.reason.clone())
                        .or_else(|| match &outcome {
                            Err(WorkflowError::AgentStopped { reason, .. }) => Some(reason.clone()),
                            Err(error) => Some(error.to_string()),
                            Ok(_) => None,
                        })
                        .unwrap_or_default();
                    let reason = reason.trim().trim_end_matches('.').to_string();
                    let by_caller = record.stopped_by_caller.clone();
                    let who = match (&by_caller, workflow_stopped, &lead_stop) {
                        (Some(why), ..) if why.is_empty() => "you stopped it".to_string(),
                        (Some(why), ..) => format!("you stopped it: {why}"),
                        (None, true, _) => format!("it was stopped with the workflow ({reason})"),
                        (None, false, Some(words)) => words.clone(),
                        (None, false, None) => {
                            format!("the workflow's host stopped it ({reason})")
                        }
                    };
                    let retired = stop.as_ref().is_some_and(StopRecord::is_retired);
                    let progress = result
                        .as_ref()
                        .filter(|result| !result.summary.trim().is_empty())
                        .map(|result| {
                            format!("Its progress report:\n\n{}\n\n", result.summary.trim())
                        })
                        .unwrap_or_default();
                    let next = if retired {
                        "The host retired it, so it can't be restarted."
                    } else {
                        "message_agent restarts it where it stopped."
                    };
                    let workers = self
                        .stopped_workers_news(&record, stops_workers)
                        .map(|news| format!("{news}\n\n"))
                        .unwrap_or_default();
                    (
                        SubagentState::Stopped,
                        MailKind::Stopped,
                        format!("{handle} (agent `{agent}`) stopped before it finished: {who}."),
                        format!("{progress}{workers}{next}"),
                        SubagentEventKind::Stopped {
                            reason: by_caller.unwrap_or(reason),
                            by_caller: record.stopped_by_caller.is_some(),
                        },
                    )
                } else {
                    let pause = result.as_ref().and_then(paused_error);
                    let paused = pause.is_some();
                    let error = pause.unwrap_or_else(|| match &outcome {
                        Ok(result) => result
                            .error
                            .clone()
                            .unwrap_or_else(|| format!("its run ended {:?}", result.status)),
                        Err(error) => error.to_string(),
                    });
                    let workers = self.stopped_workers_news(&record, stops_workers);
                    let (heading, body) =
                        error_news(&record, &error, workers.as_deref(), result.as_ref());
                    if paused {
                        (
                            SubagentState::Stopped,
                            MailKind::Stopped,
                            heading,
                            body,
                            SubagentEventKind::Stopped {
                                reason: error,
                                by_caller: false,
                            },
                        )
                    } else {
                        (
                            SubagentState::Failed,
                            MailKind::Failed,
                            heading,
                            body,
                            SubagentEventKind::Failed { error },
                        )
                    }
                }
            }
        };
        let report = result
            .as_ref()
            .map(|result| result.summary.clone())
            .filter(|summary| !summary.trim().is_empty());
        let error = match &event {
            SubagentEventKind::Failed { error } => Some(error.clone()),
            SubagentEventKind::Stopped { reason, .. } => Some(reason.clone()),
            _ => None,
        };
        // Asked before the board's lock is taken, of the run as it ended.
        let note = {
            let mut ended = record.clone();
            settle_record(&mut ended, state, report.clone(), error.clone());
            report_note(self.config(), &ended, result.as_ref())
        };
        let body = with_note(body, note);
        // Publish the terminal state and its news together, so a host
        // checking for idle workers cannot miss the final report.
        let (record, item) = {
            let mut board = self.state.lock();
            let Some(record) = board.runs.iter_mut().find(|run| run.run_id == run_id) else {
                return;
            };
            settle_record(record, state, report, error);
            // Under the board's lock, where a stop is recorded too, so that
            // a stop is either seen here or finds the run settled.
            self.lead_stops.lock().remove(&run_id);
            let record = record.clone();
            let item = self.add_mail(
                &mut board,
                record.caller_run_id,
                MailSender::Run(run_id),
                kind,
                heading,
                body,
            );
            (record, item)
        };
        self.bump();
        self.emit(&record, event);
        if lead_stop.is_some() {
            // Its lead stopped or ended too, and isn't told to start a turn.
            self.posted_quietly(ctx);
        } else {
            self.posted(ctx, &item);
        }
        // Its moved calls' and monitors' notes would reach no one. Its
        // commands go on (a server it started for its lead, say).
        #[cfg(any(unix, windows))]
        if let Some(jobs) = &ctx.background_jobs {
            jobs.stop_owner_watchers(run_id);
        }
        // Its subagents would report to a run that is gone, and spend on
        // work no one reads. When the workflow stops, all runs stop anyway.
        if stops_workers {
            self.stop_workers_of(
                ctx,
                &record,
                &StopRequest::new(stop_kind, "").wrap_up(STOP_WRAP_UP),
                &format!("its lead {} ended", record.handle),
            );
        }
        if !workflow_stopped {
            self.start_queued(ctx);
        }
    }

    /// Relaunches the subagents a stop of the workflow ended, or that were
    /// running when it ended, and returns their handles. The news that one stopped,
    /// which its lead hasn't received, is withdrawn, and it goes on. A subagent
    /// whose own lead (a subagent too) isn't running or relaunched is not
    /// relaunched, since it would report to a run that is gone. It is
    /// stopped instead, and its lead is told.
    pub(crate) fn resume_all(&self, ctx: &Arc<SharedContext>) -> Vec<String> {
        let runs = self
            .records()
            .into_iter()
            .filter(|run| {
                matches!(
                    run.state,
                    SubagentState::Interrupted | SubagentState::Queued
                ) || (run.state == SubagentState::Stopped && stopped_with_workflow(ctx, run.run_id))
            })
            .collect::<Vec<_>>();
        let (runs, orphans) = self.split_orphans(runs);
        for orphan in orphans {
            self.stop_orphan(ctx, orphan);
        }
        let withdrawn = {
            let mut state = self.state.lock();
            let before = state.mail.len();
            state.mail.retain(|item| {
                item.kind != MailKind::Stopped
                    || item.delivered_at.is_some()
                    || !runs
                        .iter()
                        .any(|run| item.from == MailSender::Run(run.run_id))
            });
            state.mail.len() != before
        };
        if withdrawn {
            self.bump();
            self.save_soon(ctx);
        }
        let mut resumed = Vec::new();
        for run in runs {
            let launch = run.pending.clone().unwrap_or(PendingLaunch::Resume {
                message: String::new(),
            });
            if run.state == SubagentState::Queued {
                // Its place comes in turn, unless it started or stopped since.
                let mut state = self.state.lock();
                if let Some(record) = state.runs.iter_mut().find(|record| {
                    record.run_id == run.run_id && record.state == SubagentState::Queued
                }) {
                    record.pending = Some(launch);
                    resumed.push(run.handle);
                }
                continue;
            }
            if self.launch(ctx, run.run_id, launch) {
                resumed.push(run.handle);
            }
        }
        self.start_queued(ctx);
        resumed
    }

    /// Splits `runs`, the subagents to relaunch, into those whose lead is
    /// running, relaunched too or driven by the host, and the orphans.
    fn split_orphans(
        &self,
        runs: Vec<SubagentRecord>,
    ) -> (Vec<SubagentRecord>, Vec<SubagentRecord>) {
        let state = self.state.lock();
        let mut relaunched: Vec<Uuid> = Vec::new();
        loop {
            let before = relaunched.len();
            for run in &runs {
                let lead_goes_on = state
                    .runs
                    .iter()
                    .find(|lead| lead.run_id == run.caller_run_id)
                    .is_none_or(|lead| {
                        // A queued lead is among the runs to relaunch too.
                        lead.state == SubagentState::Running || relaunched.contains(&lead.run_id)
                    });
                if lead_goes_on && !relaunched.contains(&run.run_id) {
                    relaunched.push(run.run_id);
                }
            }
            if relaunched.len() == before {
                break;
            }
        }
        runs.into_iter()
            .partition(|run| relaunched.contains(&run.run_id))
    }

    /// Subagent `orphan` isn't relaunched because its lead isn't running. It
    /// stays stopped (or becomes so), and its lead gets the news when it
    /// runs again. A message from the lead then restarts it.
    fn stop_orphan(&self, ctx: &Arc<SharedContext>, orphan: SubagentRecord) {
        let lead = {
            let state = self.state.lock();
            state
                .runs
                .iter()
                .find(|lead| lead.run_id == orphan.caller_run_id)
                .map_or_else(String::new, |lead| lead.handle.clone())
        };
        let reason = format!("its lead {lead} isn't running");
        let record = {
            let mut state = self.state.lock();
            let Some(record) = state
                .runs
                .iter_mut()
                .find(|record| record.run_id == orphan.run_id)
            else {
                return;
            };
            // Only a run still in the state it was chosen in is stopped. One a
            // stop of the workflow ended has its stop news already, and one a
            // removal closed or a message started since stays as it is.
            if record.state != orphan.state
                || !matches!(
                    orphan.state,
                    SubagentState::Interrupted | SubagentState::Queued
                )
            {
                return;
            }
            move_to(record, SubagentState::Stopped);
            record.error = Some(reason.clone());
            record.pending = None;
            record.asking = false;
            let record = record.clone();
            self.add_mail(
                &mut state,
                record.caller_run_id,
                MailSender::Run(record.run_id),
                MailKind::Stopped,
                format!(
                    "{} (agent `{}`) stopped before it was relaunched: {reason}.",
                    record.handle, record.agent
                ),
                "message_agent restarts it where it stopped.".to_string(),
            );
            record
        };
        self.emit(
            &record,
            SubagentEventKind::Stopped {
                reason,
                by_caller: false,
            },
        );
        self.posted_quietly(ctx);
    }

    // ----- messages, waits and stops -----

    /// Sends `text` from run `from` to `to` (a run id, or `lead`), returning the
    /// tool's result.
    pub(crate) fn message(
        &self,
        ctx: &Arc<SharedContext>,
        from: Uuid,
        to: &str,
        text: &str,
    ) -> Result<String, String> {
        self.send(ctx, from, to, text, None)
    }

    /// Sends the host's `text` (its user's, say) to subagent `to` as a
    /// message from the subagent's lead goes, under `heading`, with a copy
    /// for the lead under `copy_heading` (a copy doesn't start a turn of
    /// it). An empty `copy_heading` sends no copy.
    pub(crate) fn host_message(
        &self,
        ctx: &Arc<SharedContext>,
        to: &str,
        text: &str,
        heading: &str,
        copy_heading: &str,
    ) -> Result<String, String> {
        let lead = {
            let state = self.state.lock();
            find(&state, to).map(|run| run.caller_run_id)
        };
        let lead = lead.ok_or_else(|| format!("there is no agent run {}", to.trim()))?;
        self.send(ctx, lead, to, text, Some((heading, copy_heading)))
    }

    /// [`message`](Self::message), or with `host`'s headings
    /// [`host_message`](Self::host_message).
    fn send(
        &self,
        ctx: &Arc<SharedContext>,
        from: Uuid,
        to: &str,
        text: &str,
        host: Option<(&str, &str)>,
    ) -> Result<String, String> {
        let config = self.config.as_ref().ok_or("subagents are off")?;
        let text = text.trim();
        if text.is_empty() {
            return Err("the message is empty".to_string());
        }
        let recipient = self.recipient(from, to)?;
        let me = self.record(from);
        let my_name = me
            .as_ref()
            .map(|me| format!("{} (agent `{}`)", me.handle, me.agent));
        let (to_id, heading, about) = match &recipient {
            Recipient::Subagent(run) => {
                match run.state {
                    SubagentState::Closed => {
                        return Err(format!(
                            "{}'s workspace was removed, so it can't continue; start a new agent run",
                            run.handle
                        ));
                    }
                    SubagentState::Failed
                        if !recorded_result(ctx, run.run_id)
                            .as_ref()
                            .is_some_and(resumable) =>
                    {
                        return Err(format!(
                            "{} can't continue ({}); start a new agent run",
                            run.handle,
                            run.error.as_deref().unwrap_or("its run failed")
                        ));
                    }
                    SubagentState::Stopped
                        if recorded_result(ctx, run.run_id)
                            .and_then(|result| result.stopped_by)
                            .is_some_and(|stop| stop.is_retired()) =>
                    {
                        return Err(format!(
                            "the workflow's host retired {}, so it can't continue",
                            run.handle
                        ));
                    }
                    _ => {}
                }
                let heading = match host {
                    Some((heading, _)) => heading.to_string(),
                    None if run.asking => "Your lead answers your question:".to_string(),
                    None => "Your lead sent you a message:".to_string(),
                };
                (run.run_id, heading, run.clone())
            }
            Recipient::Lead(lead) => {
                let me = me.clone().ok_or("you have no lead")?;
                (
                    *lead,
                    format!(
                        "{} sent you a message (it goes on working):",
                        my_name.clone().unwrap_or_default()
                    ),
                    me,
                )
            }
            Recipient::Peer(peer) => {
                let me = me.clone().ok_or("you have no lead")?;
                if peer.state == SubagentState::Closed {
                    return Err(format!(
                        "{}'s workspace was removed: it can't run again",
                        peer.handle
                    ));
                }
                (
                    peer.run_id,
                    format!(
                        "{}, another agent run of your lead, sent you a message:",
                        my_name.clone().unwrap_or_default()
                    ),
                    me,
                )
            }
        };
        let (item, copy) = {
            let mut state = self.state.lock();
            match &recipient {
                // The lead steps in, so its runs may exchange messages again.
                Recipient::Subagent(run) => state
                    .peer_counts
                    .retain(|(a, b, _)| *a != run.run_id && *b != run.run_id),
                Recipient::Peer(peer) => {
                    let pair = ordered(from, peer.run_id);
                    let count = match state
                        .peer_counts
                        .iter_mut()
                        .find(|(a, b, _)| (*a, *b) == pair)
                    {
                        Some((_, _, count)) => {
                            *count += 1;
                            *count
                        }
                        None => {
                            state.peer_counts.push((pair.0, pair.1, 1));
                            1
                        }
                    };
                    if count > config.max_peer_messages {
                        if let Some((_, _, count)) = state
                            .peer_counts
                            .iter_mut()
                            .find(|(a, b, _)| (*a, *b) == pair)
                        {
                            *count -= 1;
                        }
                        return Err(format!(
                            "you and {} have sent each other {} messages since your lead last wrote to either of you, the most allowed: tell your lead (message_agent to \"lead\") what you need instead",
                            peer.handle, config.max_peer_messages
                        ));
                    }
                }
                Recipient::Lead(_) => {}
            }
            let item = self.add_mail(
                &mut state,
                to_id,
                MailSender::Run(from),
                MailKind::Message,
                heading,
                text.to_string(),
            );
            let copy = match &recipient {
                Recipient::Peer(peer) if config.copy_peer_messages_to_lead => Some(self.add_mail(
                    &mut state,
                    peer.caller_run_id,
                    MailSender::Run(from),
                    MailKind::Copy,
                    format!(
                        "{} sent {} a message (a copy for you):",
                        my_name.clone().unwrap_or_default(),
                        peer.handle
                    ),
                    text.to_string(),
                )),
                Recipient::Subagent(_) => host
                    .filter(|(_, copy_heading)| !copy_heading.is_empty())
                    .map(|(_, copy_heading)| {
                        self.add_mail(
                            &mut state,
                            from,
                            MailSender::Host,
                            MailKind::Copy,
                            copy_heading.to_string(),
                            text.to_string(),
                        )
                    }),
                _ => None,
            };
            (item, copy)
        };
        self.emit(
            &about,
            SubagentEventKind::Message {
                mail_id: item.id,
                from,
                to: to_id,
            },
        );
        self.posted(ctx, &item);
        if let Some(copy) = &copy {
            self.posted(ctx, copy);
        }
        Ok(match &recipient {
            Recipient::Subagent(run) => {
                let now = self.record(run.run_id).map_or(run.state, |run| run.state);
                match (run.state, now) {
                    (_, SubagentState::Queued) if run.state != SubagentState::Queued => format!(
                        "Sent: {} goes on with your message once an agent run ends (the most are running).",
                        run.handle
                    ),
                    (SubagentState::Queued, _) => {
                        format!("Sent: {} reads it when it starts.", run.handle)
                    }
                    (SubagentState::Running, _) if run.asking => {
                        format!("Sent: {} gets it as the answer to its question.", run.handle)
                    }
                    (SubagentState::Running, _) => {
                        format!("Sent: {} reads it at its next step.", run.handle)
                    }
                    (SubagentState::Finished, _) => format!(
                        "Sent: {} continues its task with your message, with its context; its new report reaches you when it finishes.",
                        run.handle
                    ),
                    _ => format!(
                        "Sent: {} restarts where it stopped, with your message; its report reaches you when it finishes.",
                        run.handle
                    ),
                }
            }
            Recipient::Lead(_) => {
                "Sent. Your lead's answer, if any, reaches you at your next step (or through wait_for_agents).".to_string()
            }
            Recipient::Peer(peer) => format!("Sent to {}.", peer.handle),
        })
    }

    /// Whom `to` names for a message from run `from`.
    fn recipient(&self, from: Uuid, to: &str) -> Result<Recipient, String> {
        let to = to.trim();
        let state = self.state.lock();
        let me = state.runs.iter().find(|run| run.run_id == from);
        if to.eq_ignore_ascii_case("lead") {
            return me
                .map(|me| Recipient::Lead(me.caller_run_id))
                .ok_or_else(|| {
                    "you have no lead: you were not started as an agent run".to_string()
                });
        }
        if let Some(me) = me
            && to == me.caller_run_id.to_string()
        {
            return Ok(Recipient::Lead(me.caller_run_id));
        }
        let Some(run) = find(&state, to) else {
            return Err(unknown_run(&state, from, to));
        };
        if run.run_id == from {
            return Err("that is you".to_string());
        }
        if run.caller_run_id == from {
            return Ok(Recipient::Subagent(run.clone()));
        }
        match me {
            Some(me) if linked(me, run) => {
                if !self
                    .config
                    .as_ref()
                    .is_some_and(|config| config.peer_messages)
                {
                    return Err("messages between agent runs are off in this workflow".to_string());
                }
                Ok(Recipient::Peer(run.clone()))
            }
            Some(me) if me.caller_run_id == run.caller_run_id => Err(format!(
                "your lead hasn't linked you with {}: message your lead (to \"lead\") instead",
                run.handle
            )),
            _ => Err(unknown_run(&state, from, to)),
        }
    }

    /// Lets `runs`, all run `caller`'s, message each other.
    pub(crate) fn link(&self, caller: Uuid, runs: &[String]) -> Result<String, String> {
        if !self
            .config
            .as_ref()
            .is_some_and(|config| config.peer_messages)
        {
            return Err("messages between agent runs are off in this workflow".to_string());
        }
        let mut state = self.state.lock();
        let mut ids = Vec::new();
        for id in runs {
            let run = find(&state, id)
                .filter(|run| run.caller_run_id == caller)
                .ok_or_else(|| format!("{id} is not one of your agent runs"))?;
            if !ids.contains(&run.run_id) {
                ids.push(run.run_id);
            }
        }
        if ids.len() < 2 {
            return Err("name at least two of your agent runs".to_string());
        }
        for run in &mut state.runs {
            if ids.contains(&run.run_id) {
                for id in &ids {
                    if *id != run.run_id && !run.peers.contains(id) {
                        run.peers.push(*id);
                    }
                }
            }
        }
        // A new start for their exchanges.
        state
            .peer_counts
            .retain(|(a, b, _)| !(ids.contains(a) && ids.contains(b)));
        let handles = state
            .runs
            .iter()
            .filter(|run| ids.contains(&run.run_id))
            .map(|run| run.handle.clone())
            .collect::<Vec<_>>();
        drop(state);
        self.bump();
        Ok(format!(
            "{} may message each other now (message_agent with each other's ids). Tell them, if they don't know each other's ids.",
            handles.join(", ")
        ))
    }

    /// Waits for mail for run `me`, as `wait_for_agents` does, returning the
    /// tool's result. It ends `timeout` after `started`, the time the call
    /// began, and the call's `signals` end it early when it is stopped,
    /// moved to the background, or context arrives for it.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn wait(
        &self,
        ctx: &Arc<SharedContext>,
        me: Uuid,
        agent_name: &str,
        runs: Option<Vec<String>>,
        all: bool,
        started: tokio::time::Instant,
        timeout: Duration,
        signals: &WaitSignals<'_>,
    ) -> Result<String, String> {
        let WaitSignals {
            stop,
            moved,
            context_arrived,
            claude_code,
        } = signals;
        // The wait takes its mail and sees its notes itself, below, so mail
        // from runs it doesn't wait for, which the run's turn context source
        // holds too, doesn't end it.
        let context_arrived = &context_arrived.without_updates();
        // Only a caller in Claude Code has a limit on its result.
        let budget = if *claude_code {
            WAIT_MAIL_BYTES
        } else {
            usize::MAX
        };
        // The runs waited for, by id.
        let wanted = match &runs {
            None => None,
            Some(ids) => {
                let state = self.state.lock();
                let mine = state.runs.iter().find(|run| run.run_id == me);
                let mut wanted = Vec::new();
                for id in ids {
                    // Its own subagents, and the peers its lead linked it with
                    // (whose messages end the wait). The ids of other runs
                    // would only wait for the whole limit.
                    let run = find(&state, id)
                        .filter(|run| {
                            run.caller_run_id == me || mine.is_some_and(|me| linked(me, run))
                        })
                        .ok_or_else(|| unknown_run(&state, me, id))?;
                    wanted.push(run.run_id);
                }
                Some(wanted)
            }
        };
        let lead = self.record(me).map(|record| record.caller_run_id);
        // While it waits for subagents of its own, a subagent holds no place.
        struct Waiting<'a>(&'a Board, Uuid);
        impl Drop for Waiting<'_> {
            fn drop(&mut self) {
                self.0.waiting.lock().remove(&self.1);
            }
        }
        let _waiting = Waiting(self, me);
        let mut version = self.version.subscribe();
        let mut notes = ctx.notes.watch();
        // The wait ends `timeout` after the call started, whatever the checks
        // and the locks above took. The limit is at most a day, so a time
        // that can't be counted doesn't happen, and it would end the wait at
        // once.
        let deadline = started.checked_add(timeout).unwrap_or(started);
        let mut collected: Vec<MailItem> = Vec::new();
        // What the items collected take of the result's room.
        let mut bytes = 0;
        let mut stopping = ctx.run_control.agent_stopping(me);
        loop {
            version.borrow_and_update();
            notes.borrow_and_update();
            // What came for it, of what it waits for, as far as the result
            // has room. The rest stays in the mailbox.
            let (taken, still, left) = {
                let mut state = self.state.lock();
                let now = Utc::now();
                let mut taken = Vec::new();
                let mut left = Vec::new();
                for item in &mut state.mail {
                    if item.to != me || item.delivered_at.is_some() {
                        continue;
                    }
                    let from_wanted = match (&wanted, item.from) {
                        (None, _) => true,
                        (Some(wanted), MailSender::Run(from)) => {
                            wanted.contains(&from) || Some(from) == lead
                        }
                        (Some(_), MailSender::Host) => true,
                    };
                    if !from_wanted {
                        continue;
                    }
                    let size = item.text().len() + MAIL_SEPARATOR.len();
                    // The first item always goes, cut if it must be. After
                    // one that didn't fit, none goes, to keep the order.
                    if !left.is_empty() || (bytes > 0 && bytes + size > budget) {
                        left.push(item.from);
                        continue;
                    }
                    bytes += size.min(budget);
                    item.delivered_at = Some(now);
                    taken.push(item.clone());
                }
                let left = sender_names(&state, &left);
                let still = state
                    .runs
                    .iter()
                    .filter(|run| {
                        run.caller_run_id == me
                            && run.state.is_active()
                            && wanted
                                .as_ref()
                                .is_none_or(|wanted| wanted.contains(&run.run_id))
                    })
                    .map(|run| run.handle.clone())
                    .collect::<Vec<_>>();
                (taken, still, left)
            };
            self.delivered(me, &taken);
            collected.extend(taken);
            let message = collected
                .iter()
                .any(|item| matches!(item.kind, MailKind::Message | MailKind::Question));
            let woken = collected.iter().any(|item| item.kind.wakes());
            // A result with no room left is returned as it is.
            let done = !left.is_empty()
                || if all {
                    still.is_empty() || message
                } else {
                    woken
                };
            if done && !collected.is_empty() {
                return Ok(wait_result(None, &collected, &still, &left, budget));
            }
            if still.is_empty() && lead.is_none() {
                let state = self.state.lock();
                let which = match &wanted {
                    Some(wanted) => wanted
                        .iter()
                        .filter_map(|id| state.runs.iter().find(|run| run.run_id == *id))
                        .map(|run| format!("{} is {}", run.handle, run.state.describe()))
                        .collect::<Vec<_>>()
                        .join("; "),
                    None => "none of your agent runs is running".to_string(),
                };
                let mut result = format!(
                    "Nothing to wait for: {which}. Reports that came earlier reached you already."
                );
                if !collected.is_empty() {
                    result = format!(
                        "{result}\n\n{}",
                        wait_result(None, &collected, &still, &[], budget)
                    );
                }
                return Ok(result);
            }
            if ctx.run_control.is_stopped() || ctx.run_control.is_wrapping_up() {
                return Ok(wait_result(
                    Some("Workflow stopping."),
                    &collected,
                    &still,
                    &[],
                    budget,
                ));
            }
            if *stopping.borrow_and_update() || stop.is_stopping() {
                return Ok(wait_result(
                    Some("Run stopping."),
                    &collected,
                    &still,
                    &[],
                    budget,
                ));
            }
            if ctx.notes.has_update(agent_name, me, false) {
                return Ok(wait_result(
                    Some(NOTE_ARRIVED),
                    &collected,
                    &still,
                    &[],
                    budget,
                ));
            }
            if moved.is_moved() {
                return Ok(wait_result(
                    Some(WAIT_MOVED),
                    &collected,
                    &still,
                    &[],
                    budget,
                ));
            }
            if context_arrived.has_arrived() {
                return Ok(wait_result(
                    Some(context_arrived_says(context_arrived)),
                    &collected,
                    &still,
                    &[],
                    budget,
                ));
            }
            if lead.is_some() {
                self.waits_for(ctx, me, &still);
            }
            tokio::select! {
                biased;
                _ = ctx.run_control.stopped() => {}
                _ = stop.stopping() => {}
                _ = stopping.changed() => {}
                () = moved.moved() => {}
                () = context_arrived.arrived() => {}
                _ = version.changed() => {}
                _ = notes.changed() => {}
                _ = tokio::time::sleep_until(deadline) => {
                    let state = self.state.lock();
                    let still = state
                        .runs
                        .iter()
                        .filter(|run| run.caller_run_id == me && run.state.is_active())
                        .map(|run| run.handle.clone())
                        .collect::<Vec<_>>();
                    drop(state);
                    let waited = format!(
                        "Nothing new in {} s.",
                        timeout.as_secs_f64().round() as u64
                    );
                    return Ok(wait_result(Some(&waited), &collected, &still, &[], budget));
                }
            }
        }
    }

    /// Subagent `me` is about to wait, and `still` are its subagents that
    /// are active (none if it waits for mail alone). While some are, it
    /// holds no place under [`SubagentsConfig::max_running`], and the runs
    /// queued for a place may start.
    fn waits_for(&self, ctx: &Arc<SharedContext>, me: Uuid, still: &[String]) {
        let changed = {
            let mut waiting = self.waiting.lock();
            if still.is_empty() {
                waiting.remove(&me).is_some()
            } else {
                waiting.insert(me, still.to_vec()).as_deref() != Some(still)
            }
        };
        if changed && !still.is_empty() {
            self.bump();
            self.start_queued(ctx);
        }
    }

    /// Subagent `me`'s question goes to its lead, and its lead's next
    /// message is the answer. A note, host/peer message or other waking
    /// context (`context_arrived`) also ends the wait so the subagent reads
    /// it at its next step.
    pub(crate) async fn ask(
        &self,
        ctx: &Arc<SharedContext>,
        me: Uuid,
        questions: &str,
        context_arrived: &arko_agents::ContextSignal,
    ) -> Result<(String, Vec<String>), WorkflowError> {
        let Some(record) = self.record(me) else {
            return Err(WorkflowError::Channel("not a subagent".to_string()));
        };
        let lead = record.caller_run_id;
        let item = {
            let mut state = self.state.lock();
            if let Some(run) = state.runs.iter_mut().find(|run| run.run_id == me) {
                run.asking = true;
            }
            self.add_mail(
                &mut state,
                lead,
                MailSender::Run(me),
                MailKind::Question,
                format!(
                    "{} (agent `{}`) asks you (it waits for your answer: message_agent with to \"{}\"):",
                    record.handle, record.agent, record.handle
                ),
                questions.trim().to_string(),
            )
        };
        self.emit(
            &record,
            SubagentEventKind::Message {
                mail_id: item.id,
                from: me,
                to: lead,
            },
        );
        self.posted(ctx, &item);
        struct Asking<'a>(&'a Board, Uuid);
        impl Drop for Asking<'_> {
            fn drop(&mut self) {
                if let Some(run) = self
                    .0
                    .state
                    .lock()
                    .runs
                    .iter_mut()
                    .find(|run| run.run_id == self.1)
                {
                    run.asking = false;
                }
            }
        }
        let _asking = Asking(self, me);
        let mut version = self.version.subscribe();
        let deadline = tokio::time::Instant::now() + QUESTION_TIMEOUT;
        loop {
            version.borrow_and_update();
            let answer = {
                let mut state = self.state.lock();
                let now = Utc::now();
                state
                    .mail
                    .iter_mut()
                    .find(|item| {
                        item.to == me
                            && item.delivered_at.is_none()
                            && item.from == MailSender::Run(lead)
                    })
                    .map(|item| {
                        item.delivered_at = Some(now);
                        item.clone()
                    })
            };
            if let Some(answer) = answer {
                self.delivered(me, std::slice::from_ref(&answer));
                return Ok((answer.text(), vec![format!("mail:{}", answer.id)]));
            }
            if context_arrived.has_arrived() {
                let message = if context_arrived.note_waits() {
                    "A note for you arrived while you waited for your lead's answer. It follows. Ask again if you still need their answer."
                } else {
                    "An update for you arrived while you waited for your lead's answer. It follows. Ask again if you still need their answer."
                };
                return Ok((message.to_string(), Vec::new()));
            }
            tokio::select! {
                biased;
                _ = ctx.run_control.stopped() => {
                    return Err(ctx.run_control.error().unwrap_or(WorkflowError::Cancelled));
                }
                _ = version.changed() => {}
                () = context_arrived.arrived() => {}
                _ = tokio::time::sleep_until(deadline) => {
                    return Ok((
                        format!(
                            "Your lead didn't answer within {} minutes. Decide yourself, and say what you decided in your report.",
                            QUESTION_TIMEOUT.as_secs() / 60
                        ),
                        Vec::new(),
                    ));
                }
            }
        }
    }

    /// Applies a stop received while the driver was preparing this launch.
    /// Called just after `begin_run`, before the agent runtime is spawned.
    pub(crate) fn registered(&self, ctx: &Arc<SharedContext>, run_id: Uuid) {
        let mut starting = self.starting.lock();
        if let Some(Some((mut request, at))) = starting.remove(&run_id) {
            if let Some(wrap_up) = &mut request.wrap_up {
                wrap_up.within = wrap_up.within.saturating_sub(at.elapsed());
                if wrap_up.within.is_zero() {
                    request.wrap_up = None;
                }
            }
            crate::workflow::cancel::WorkflowCancelHandle::new(ctx).stop_run(
                run_id,
                request,
                RunStopIntent::Relaunch,
            );
        }
    }

    pub(crate) fn stop_subagent(
        &self,
        ctx: &Arc<SharedContext>,
        run_id: Uuid,
        request: StopRequest,
    ) -> bool {
        self.request_stop(ctx, run_id, request, StopOrigin::Host)
            .is_some()
    }

    /// Returns whether a changed stop belongs to a running (rather than
    /// queued) subagent. State selection and startup stops share the launch
    /// locks, so a queued stop cannot be overtaken by a driver starting it.
    /// A stop that changes anything reaches the subagent's own active
    /// subagents too, and theirs in turn.
    fn request_stop(
        &self,
        ctx: &Arc<SharedContext>,
        run_id: Uuid,
        request: StopRequest,
        origin: StopOrigin,
    ) -> Option<bool> {
        if ctx.run_control.is_stopped() {
            return None;
        }
        let reason = match &origin {
            StopOrigin::Caller(reason) => reason.clone(),
            StopOrigin::Host | StopOrigin::Lead(_) => request.reason.clone(),
        };
        let by_caller = matches!(origin, StopOrigin::Caller(_));
        let stop_record = StopRecord {
            kind: request.kind,
            reason: request.reason.clone(),
            timestamp: Utc::now(),
            intent: Some(RunStopIntent::Relaunch),
        };
        let for_workers = request.clone();
        let (record, running, item) = {
            let mut state = self.state.lock();
            let record = state.runs.iter_mut().find(|run| run.run_id == run_id)?;
            match record.state {
                SubagentState::Queued => {
                    move_to(record, SubagentState::Stopped);
                    record.error = Some(reason.clone());
                    record.pending = None;
                    record.asking = false;
                    let record = record.clone();
                    let (who, why) = match &origin {
                        StopOrigin::Caller(_) => ("you stopped it".to_string(), reason.clone()),
                        StopOrigin::Host => {
                            ("the workflow's host stopped it".to_string(), reason.clone())
                        }
                        StopOrigin::Lead(words) => (words.clone(), String::new()),
                    };
                    let why = if why.is_empty() {
                        String::new()
                    } else {
                        format!(": {why}")
                    };
                    let item = self.add_mail(
                        &mut state,
                        record.caller_run_id,
                        MailSender::Run(run_id),
                        MailKind::Stopped,
                        format!(
                            "{} (agent `{}`) stopped before it started: {who}{why}.",
                            record.handle, record.agent
                        ),
                        "message_agent starts it later.".to_string(),
                    );
                    (record, false, Some(item))
                }
                SubagentState::Running => {
                    let mut starting = self.starting.lock();
                    if let Some(pending) = starting.get_mut(&run_id) {
                        match pending {
                            Some((first, _))
                                if first.wrap_up.is_some() && request.wrap_up.is_none() =>
                            {
                                first.wrap_up = None;
                            }
                            Some(_) => return None,
                            None => *pending = Some((request, std::time::Instant::now())),
                        }
                    } else if !crate::workflow::cancel::WorkflowCancelHandle::new(ctx).stop_run(
                        run_id,
                        request,
                        RunStopIntent::Relaunch,
                    ) {
                        return None;
                    }
                    match &origin {
                        StopOrigin::Caller(reason) if record.stopped_by_caller.is_none() => {
                            record.stopped_by_caller = Some(reason.clone());
                        }
                        StopOrigin::Lead(words) if record.stop_requested.is_none() => {
                            self.lead_stops.lock().insert(run_id, words.clone());
                        }
                        _ => {}
                    }
                    record.stop_requested.get_or_insert(stop_record);
                    (record.clone(), true, None)
                }
                _ => return None,
            }
        };
        self.bump();
        if running {
            self.save_soon(ctx);
        } else {
            self.emit(
                &record,
                SubagentEventKind::Stopped {
                    reason: reason.clone(),
                    by_caller,
                },
            );
            let news = item.expect("queued stop has news");
            match origin {
                // Its lead stopped too, and isn't told to start a turn for it.
                StopOrigin::Lead(_) => self.posted_quietly(ctx),
                _ => self.posted(ctx, &news),
            }
        }
        self.stop_workers_of(
            ctx,
            &record,
            &for_workers,
            &format!("its lead {} was stopped", record.handle),
        );
        Some(running)
    }

    /// The mailbox changed in a way that wakes no one.
    fn posted_quietly(&self, ctx: &Arc<SharedContext>) {
        self.bump();
        self.save_soon(ctx);
    }

    /// Stops run `lead`'s active subagents for `why` (`its lead r1 was
    /// stopped`), the way `request` stops the run, with its kind and its
    /// wrap-up if it has one. Their own subagents follow.
    fn stop_workers_of(
        &self,
        ctx: &Arc<SharedContext>,
        lead: &SubagentRecord,
        request: &StopRequest,
        why: &str,
    ) {
        let workers = self.active_workers_of(lead.run_id);
        for worker in workers {
            let request = StopRequest {
                kind: request.kind,
                reason: why.to_string(),
                wrap_up: request.wrap_up.as_ref().map(|wrap_up| WrapUp {
                    within: wrap_up.within,
                    message: None,
                }),
            };
            self.request_stop(
                ctx,
                worker.run_id,
                request,
                StopOrigin::Lead(why.to_string()),
            );
        }
    }

    /// For the news that run `lead` stopped or failed, the sentence naming
    /// the subagents that stop with it (`stops` says they do), if it has any.
    /// They are the ones still active, which stop as it ends, and the ones
    /// that stopped when its own stop reached them, which may have ended
    /// first.
    fn stopped_workers_news(&self, lead: &SubagentRecord, stops: bool) -> Option<String> {
        if !stops {
            return None;
        }
        let because = format!("its lead {} ", lead.handle);
        let handles = self
            .state
            .lock()
            .runs
            .iter()
            .filter(|run| {
                run.caller_run_id == lead.run_id
                    && (run.state.is_active()
                        || (run.state == SubagentState::Stopped
                            && run.since >= lead.since
                            && run
                                .error
                                .as_deref()
                                .is_some_and(|why| why.starts_with(&because))))
            })
            .map(|run| run.handle.clone())
            .collect::<Vec<_>>();
        match handles.as_slice() {
            [] => None,
            [one] => Some(format!("Its worker {one} stopped with it.")),
            many => Some(format!(
                "Its workers {} stopped with it.",
                handles_in_words(many)
            )),
        }
    }

    /// The subagents that run, or wait to run, for run `lead`.
    fn active_workers_of(&self, lead: Uuid) -> Vec<SubagentRecord> {
        self.state
            .lock()
            .runs
            .iter()
            .filter(|run| run.caller_run_id == lead && run.state.is_active())
            .cloned()
            .collect()
    }

    /// What a subagent run `run` that started subagents still running is
    /// told when it tries to complete, which is the runs and what to do. `None` for
    /// a run that isn't a subagent (a host's run may end its turn with
    /// subagents running) and for one with none running.
    pub(crate) fn unfinished_workers(&self, run: Uuid) -> Option<String> {
        if !self.is_subagent(run) {
            return None;
        }
        // A model that keeps asking is not refused for ever.
        let tries = {
            let mut refusals = self.refusals.lock();
            let tries = refusals.entry(run).or_insert(0);
            if *tries >= MAX_COMPLETE_REFUSALS {
                return None;
            }
            *tries += 1;
            *tries
        };
        let workers = self
            .active_workers_of(run)
            .into_iter()
            .map(|worker| {
                let state = match worker.state {
                    SubagentState::Queued => "queued",
                    _ if worker.asking => "asking you a question",
                    _ => "running",
                };
                format!("{} ({state})", worker.handle)
            })
            .collect::<Vec<_>>();
        let (unfinished, what_to_do) = match workers.as_slice() {
            [] => {
                self.refusals.lock().remove(&run);
                return None;
            }
            [one] => (
                format!("Your agent run {one} hasn't finished."),
                "Wait for it with wait_for_agents, or stop it with stop_agent",
            ),
            many => (
                format!(
                    "Your agent runs {} haven't finished.",
                    handles_in_words(many)
                ),
                "Wait for them with wait_for_agents, or stop the ones you don't need with stop_agent",
            ),
        };
        let warning = match MAX_COMPLETE_REFUSALS - tries {
            0 => " That was the last refusal. Your next complete_task is accepted, and the agent runs that still work are stopped.".to_string(),
            1 | 2 => format!(
                " This is refusal {tries} of {MAX_COMPLETE_REFUSALS}. After refusal {MAX_COMPLETE_REFUSALS}, your next complete_task is accepted and the agent runs that still work are stopped."
            ),
            _ => String::new(),
        };
        Some(format!(
            "{unfinished} {what_to_do}, then report again.{warning}"
        ))
    }

    /// Run `run` did something other than call `complete_task`, so its
    /// refusals so far don't count against it.
    pub(crate) fn forget_refusals(&self, run: Uuid) {
        let mut refusals = self.refusals.lock();
        if !refusals.is_empty() {
            refusals.remove(&run);
        }
    }

    /// What a run is told again when its conversation is replaced or
    /// compacted, which is its subagents that still run or wait to run.
    /// `None` when there are none.
    pub(crate) fn workers_section(&self, run: Uuid) -> Option<String> {
        const SHOWN: usize = 20;
        let state = self.state.lock();
        let now = Utc::now();
        let workers = state
            .runs
            .iter()
            .filter(|worker| worker.caller_run_id == run && worker.state.is_active())
            .collect::<Vec<_>>();
        if workers.is_empty() {
            return None;
        }
        let waiting = self.waiting.lock();
        let mut text = "# Your workers\nThese agent runs of yours still work, and their reports reach you as they finish. wait_for_agents waits for them, list_agents lists them with more detail, and stop_agent stops one.".to_string();
        for worker in workers.iter().take(SHOWN) {
            let doing = match (worker.state, waiting.get(&worker.run_id)) {
                (SubagentState::Queued, _) => "queued".to_string(),
                (_, _) if worker.asking => {
                    "running (waiting for your answer to its question)".to_string()
                }
                (_, Some(handles)) => format!("running (waiting for {})", handles.join(", ")),
                (_, None) => "running".to_string(),
            };
            let place = match worker
                .isolated
                .as_ref()
                .and_then(|isolated| isolated.branch.as_ref())
            {
                Some(branch) => format!(", on branch {branch}"),
                None => String::new(),
            };
            text.push_str(&format!(
                "\n- {} (agent `{}`, {doing} {}{place}): {}",
                worker.handle,
                worker.agent,
                ago(worker.since, now),
                cut(&worker.task, 200)
            ));
        }
        if workers.len() > SHOWN {
            text.push_str(&format!(
                "\n- ({} more, list_agents shows all of them.)",
                workers.len() - SHOWN
            ));
        }
        Some(text)
    }

    /// The handles of the subagents of run `lead` that run or wait to run,
    /// and of theirs in turn.
    fn active_descendants(&self, lead: Uuid) -> Vec<String> {
        let state = self.state.lock();
        let mut found: Vec<&SubagentRecord> = Vec::new();
        let mut leads = vec![lead];
        // Each run once, also if damaged records make a cycle of leads.
        let mut seen = std::collections::HashSet::from([lead]);
        while let Some(next) = leads.pop() {
            for run in &state.runs {
                if run.caller_run_id == next && run.state.is_active() && seen.insert(run.run_id) {
                    found.push(run);
                    leads.push(run.run_id);
                }
            }
        }
        let mut handles = found
            .into_iter()
            .map(|run| (run.created, run.handle.clone()))
            .collect::<Vec<_>>();
        handles.sort();
        handles.into_iter().map(|(_, handle)| handle).collect()
    }

    /// Stops run `id` of caller `caller`, as `stop_agent` does, returning the tool's
    /// result.
    pub(crate) async fn stop(
        &self,
        ctx: &Arc<SharedContext>,
        caller: Uuid,
        id: &str,
        reason: &str,
        remove_workspace: bool,
    ) -> Result<String, String> {
        let run = {
            let state = self.state.lock();
            find(&state, id)
                .filter(|run| run.caller_run_id == caller)
                .cloned()
                .ok_or_else(|| unknown_run(&state, caller, id))?
        };
        let handle = run.handle.clone();
        if remove_workspace && run.isolated.is_none() {
            return Err(format!("{handle} has no isolated workspace to remove"));
        }
        let reason = reason.trim().to_string();
        let why = if reason.is_empty() {
            "your lead stopped you".to_string()
        } else {
            format!("your lead stopped you: {reason}")
        };
        let workers = self.active_descendants(run.run_id);
        let stopped = self.request_stop(
            ctx,
            run.run_id,
            StopRequest::operator(why).wrap_up(STOP_WRAP_UP),
            StopOrigin::Caller(reason),
        );
        if stopped.is_none() && !remove_workspace {
            return Ok(format!("{handle} is already stopped or stopping."));
        }
        let stopping = stopped == Some(true);
        // Its agent runs stop with it.
        let with_it = match workers.as_slice() {
            [] => String::new(),
            [one] => format!(" Its own agent run {one} is stopping with it."),
            many => format!(
                " Its own agent runs {} are stopping with it.",
                handles_in_words(many)
            ),
        };
        if !remove_workspace {
            return Ok(if stopping {
                format!(
                    "{handle} is stopping: it saves its progress, and its report reaches you.{with_it} message_agent restarts it later, where it stopped."
                )
            } else {
                format!(
                    "Stopped {handle} before it started.{with_it} message_agent starts it later."
                )
            });
        }
        // Removed once its run has ended.
        let ended = async {
            let mut version = self.version.subscribe();
            loop {
                version.borrow_and_update();
                if self
                    .record(run.run_id)
                    .is_none_or(|record| !record.state.is_active())
                    && !ctx.registry.is_running(run.run_id)
                {
                    return;
                }
                if version.changed().await.is_err() {
                    return;
                }
            }
        };
        let grace = ctx.run_control.grace_period() + STOP_WRAP_UP + Duration::from_secs(5);
        if tokio::time::timeout(grace, ended).await.is_err() {
            return Err(format!("{handle} is still running; try again in a moment"));
        }
        let provider = self
            .config
            .as_ref()
            .and_then(|config| config.workspace_provider.clone())
            .ok_or("isolated workspaces are not available in this workflow")?;
        let workspace = run.isolated.clone().expect("checked above");
        // Closed before the removal, so that no message starts it again in a
        // workspace being removed, and closed in the registry too, so that
        // no continuation, resume or recovery the host asks for does. The
        // registry is asked under the board's lock, so a run the host starts
        // in between is seen here, and the board's own launches wait for the
        // same lock. It's saved before the workspace goes, so a workflow that
        // ends meanwhile resumes it closed. A removal that fails, or a call
        // dropped before the provider is asked, opens it again.
        let mut claim = {
            let mut state = self.state.lock();
            let Some(record) = state
                .runs
                .iter_mut()
                .find(|record| record.run_id == run.run_id)
            else {
                return Err(format!("there is no agent run {handle}"));
            };
            match record.state {
                SubagentState::Closed => {
                    return Err(format!("{handle}'s workspace was removed already"));
                }
                now if now.is_active() => {
                    return Err(format!("{handle} started again, so its workspace stays"));
                }
                _ => {}
            }
            if ctx.registry.close(run.run_id).is_err() {
                return Err(format!("{handle} started again, so its workspace stays"));
            }
            let before = (record.state, record.since);
            move_to(record, SubagentState::Closed);
            RemovalClaim {
                board: self,
                ctx,
                run_id: run.run_id,
                before: Some(before),
            }
        };
        self.bump();
        let removed = match save(ctx, true).await {
            Ok(()) => {
                // Dropped from here on, the call leaves the run closed, since
                // the provider may have begun.
                let before = claim.before.take();
                let removed = provider.remove(&workspace).await;
                if removed.is_err() {
                    claim.before = before;
                }
                removed
            }
            Err(error) => Err(format!(
                "{handle}'s workspace stays, because the workflow couldn't be saved: {error}"
            )),
        };
        if let Err(error) = removed {
            claim.reopen();
            return Err(error);
        }
        if let Some(record) = self.record(run.run_id) {
            self.emit(&record, SubagentEventKind::WorkspaceRemoved);
        }
        let branch = workspace.branch.map_or_else(String::new, |branch| {
            format!(" Its branch `{branch}` stays.")
        });
        Ok(format!(
            "{}Removed {handle}'s workspace {}.{branch}",
            if stopping {
                format!("Stopped {handle}. ")
            } else {
                String::new()
            },
            workspace.root.unwrap_or(workspace.path).display()
        ))
    }

    /// `list_agents`'s result for run `me`.
    pub(crate) fn list(&self, ctx: &SharedContext, me: Uuid) -> String {
        // The host describes the runs before any lock is taken.
        let described = match &self.config {
            Some(config) if config.hook.is_some() => self
                .records()
                .iter()
                .filter(|run| run.caller_run_id == me)
                .filter_map(|run| describe(config, run).map(|text| (run.run_id, text)))
                .collect::<HashMap<_, _>>(),
            _ => HashMap::new(),
        };
        let state = self.state.lock();
        let now = Utc::now();
        let mine = state
            .runs
            .iter()
            .filter(|run| run.caller_run_id == me)
            .collect::<Vec<_>>();
        if mine.is_empty() {
            return "You have started no agent runs.".to_string();
        }
        let queued = state
            .runs
            .iter()
            .filter(|run| run.state == SubagentState::Queued && run.pending.is_some())
            .map(|run| (run.since, run.run_id))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .map(|(_, id)| id)
            .collect::<Vec<_>>();
        let mut lines = Vec::new();
        for run in mine {
            let state_text = match run.state {
                SubagentState::Queued => match queued.iter().position(|id| *id == run.run_id) {
                    Some(place) => format!("queued (number {} in line)", place + 1),
                    None => "queued".to_string(),
                },
                SubagentState::Running if run.asking => {
                    "running (waiting for your answer to its question)".to_string()
                }
                SubagentState::Running => match self.waiting.lock().get(&run.run_id) {
                    Some(handles) => format!("running (waiting for {})", handles.join(", ")),
                    None => "running".to_string(),
                },
                state => state.describe().to_string(),
            };
            let place = match &run.isolated {
                Some(isolated) => match &isolated.branch {
                    Some(branch) => {
                        format!("isolated in {} (branch {branch})", isolated.path.display())
                    }
                    None => format!("isolated in {}", isolated.path.display()),
                },
                None => format!("in {}", run.workspace.display()),
            };
            let mut line = format!(
                "{} · agent `{}` · {state_text} {} · {place}\n  task: {}",
                run.handle,
                run.agent,
                ago(run.since, now),
                cut(&run.task, 200)
            );
            if let Some(text) = described.get(&run.run_id) {
                line.push_str(&format!("\n  {}", text.replace('\n', "\n  ")));
            }
            if !run.state.is_active() {
                if let Some(report) = &run.report {
                    line.push_str(&format!("\n  report: {}", cut(report, 300)));
                }
                if let Some(error) = &run.error {
                    line.push_str(&format!("\n  why: {}", cut(error, 200)));
                }
            }
            if run.all_peers {
                line.push_str("\n  may message all your other agent runs");
            } else if !run.peers.is_empty() {
                let peers = run
                    .peers
                    .iter()
                    .filter_map(|id| state.runs.iter().find(|other| other.run_id == *id))
                    .map(|other| other.handle.clone())
                    .collect::<Vec<_>>();
                line.push_str(&format!("\n  may message {}", peers.join(", ")));
            }
            let unread = state
                .mail
                .iter()
                .filter(|item| item.to == run.run_id && item.delivered_at.is_none())
                .count();
            if unread > 0 {
                line.push_str(&format!(
                    "\n  {unread} message{} it hasn't read yet",
                    if unread == 1 { "" } else { "s" }
                ));
            }
            if let Some(result) = ctx
                .agent_results
                .read()
                .iter()
                .find(|result| result.agent_run_id == run.run_id)
            {
                let cost = result.total_cost();
                if cost > 0.0 {
                    line.push_str(&format!("\n  cost so far: ${cost:.4}"));
                }
            }
            lines.push(line);
        }
        lines.join("\n")
    }

    /// Whether the host's hook offers subagent run `run_id` the tools that
    /// start agent runs. True when there is no hook or no such record. The
    /// hook is asked without any lock held.
    pub(crate) fn offers_start_tools(&self, run_id: Uuid) -> bool {
        let Some(hook) = self.config.as_ref().and_then(|config| config.hook.as_ref()) else {
            return true;
        };
        match self.record(run_id) {
            Some(record) => hook.offers_start_tools(&record),
            None => true,
        }
    }

    /// Whether the run's lead may start subagents at `depth`.
    pub(crate) fn may_start_at(&self, depth: u32) -> bool {
        self.config
            .as_ref()
            .is_some_and(|config| depth < config.max_depth)
    }
}

/// A workspace removal's claim on the run it closed. Dropped, or told to
/// reopen, while it holds the run's state from before the claim, it opens
/// the run again.
struct RemovalClaim<'a> {
    board: &'a Board,
    ctx: &'a Arc<SharedContext>,
    run_id: Uuid,
    /// The run's state and time before it was closed. Taken out while the
    /// provider removes the workspace.
    before: Option<(SubagentState, chrono::DateTime<Utc>)>,
}

impl RemovalClaim<'_> {
    fn reopen(&mut self) {
        let Some(before) = self.before.take() else {
            return;
        };
        {
            let mut state = self.board.state.lock();
            if let Some(record) = state
                .runs
                .iter_mut()
                .find(|record| record.run_id == self.run_id)
            {
                reopen_after_failed_removal(self.ctx, record, before);
            }
        }
        self.board.bump();
        self.board.save_soon(self.ctx);
    }
}

impl Drop for RemovalClaim<'_> {
    fn drop(&mut self) {
        self.reopen();
    }
}

/// Saves the workflow, its board with it, in the live checkpoint while runs
/// are live, else in a checkpoint if the workflow saves them by itself. A
/// `durable` live checkpoint is flushed to disk with its directory.
async fn save(ctx: &SharedContext, durable: bool) -> Result<(), WorkflowError> {
    let Some(persistence) = &ctx.persistence else {
        return Ok(());
    };
    if persistence.has_live_runs() {
        persistence.write_live_checkpoint(ctx, durable).await
    } else {
        persistence.auto_checkpoint(ctx).await
    }
}

/// Moves `record` to `state`, as every change of a record's state on the
/// board does, and returns whether it moved. A closed record stays closed,
/// since its workspace is removed or being removed. Only
/// [`reopen_after_failed_removal`] takes a record out of `Closed`.
fn move_to(record: &mut SubagentRecord, state: SubagentState) -> bool {
    if record.state == SubagentState::Closed {
        return false;
    }
    record.state = state;
    record.since = Utc::now();
    true
}

/// Takes `record`, closed for a removal of its workspace that failed or
/// never began, back to its state and time `before` the removal, and opens
/// its run in the registry again, so the board and the registry agree.
fn reopen_after_failed_removal(
    ctx: &SharedContext,
    record: &mut SubagentRecord,
    before: (SubagentState, chrono::DateTime<Utc>),
) {
    debug_assert_eq!(record.state, SubagentState::Closed);
    record.state = before.0;
    record.since = before.1;
    ctx.registry.reopen(record.run_id);
}

/// Settles `record` in `state` with its run's `report` and `error`. A
/// closed record stays as it is.
fn settle_record(
    record: &mut SubagentRecord,
    state: SubagentState,
    report: Option<String>,
    error: Option<String>,
) {
    if !move_to(record, state) {
        return;
    }
    if report.is_some() {
        record.report = report;
    }
    record.error = error;
    record.pending = None;
    record.stopped_by_caller = None;
    record.stop_requested = None;
    record.asking = false;
}

/// Drives subagent `run_id`'s run, launched as `launch` says, and records
/// how it ended.
async fn drive(ctx: Arc<SharedContext>, run_id: Uuid, launch: PendingLaunch) {
    let outcome = Box::pin(run(&ctx, run_id, launch)).await;
    ctx.subagents.ended(&ctx, run_id, outcome).await;
}

async fn run(
    ctx: &Arc<SharedContext>,
    run_id: Uuid,
    launch: PendingLaunch,
) -> Result<AgentResult, WorkflowError> {
    let engine = ctx
        .workflow_services
        .get()
        .map(|services| services.engine())
        .ok_or_else(|| WorkflowError::Channel("the workflow has no services".to_string()))?;
    let record = ctx
        .subagents
        .record(run_id)
        .ok_or_else(|| WorkflowError::Channel(format!("no subagent {run_id}")))?;
    let depth = record.depth;
    let launch = match (launch, ctx.subagents.config()) {
        // A run stopped before it started starts now, from its task.
        (PendingLaunch::Resume { .. }, Some(config)) if recorded_result(ctx, run_id).is_none() => {
            PendingLaunch::Start {
                prompt: subagent_prompt(&ctx.subagents, config, ctx.workflow_run_id, &record),
            }
        }
        (launch, _) => launch,
    };
    match launch {
        PendingLaunch::Start { prompt } => {
            // Prepared at the start, or again for a start a resume relaunches.
            let prepared = ctx.subagents.prepared.lock().remove(&run_id);
            let config = match prepared {
                Some(config) => config,
                None => ctx
                    .subagents
                    .prepared_config(ctx, &record)
                    .map_err(WorkflowError::BuilderInvalid)?,
            };
            ctx.registry.start(&[(run_id, record.agent.as_str())]);
            let options = StartOptions {
                reserved: Some(run_id),
                depth,
                workspace: Some(record.workspace.clone()),
                subagent: true,
                config: Some(config),
                ..StartOptions::default()
            };
            let started = engine.start_agent(&record.agent, &prompt, ctx, options)?;
            drive_to_result(started, ctx, engine.persistence()).await
        }
        PendingLaunch::Resume { message } => {
            let previous = recorded_result(ctx, run_id).ok_or_else(|| {
                WorkflowError::BuilderInvalid(format!(
                    "{} has no recorded run to continue",
                    record.handle
                ))
            })?;
            match previous.status {
                AgentRunStatus::Completed | AgentRunStatus::WaitingForInput => {
                    let prompt = if message.trim().is_empty() {
                        MAIL_AFTER_REPORT.to_string()
                    } else {
                        message
                    };
                    engine
                        .continue_nested(&previous, &prompt, ctx, depth, None)
                        .await
                }
                AgentRunStatus::Interrupted => {
                    let recovery = Recovery {
                        depth,
                        message: Some(&message),
                        ..Recovery::default()
                    };
                    engine.recover_nested(&previous, ctx, recovery).await
                }
                AgentRunStatus::Cancelled if !is_superseded(&previous) => {
                    let message = reopened_message(&message);
                    let recovery = Recovery {
                        depth,
                        message: Some(&message),
                        reopen: true,
                        ..Recovery::default()
                    };
                    engine.recover_nested(&previous, ctx, recovery).await
                }
                AgentRunStatus::Paused if paused_error(&previous).is_some() => {
                    let note = if message.trim().is_empty() {
                        "Continue your task.".to_string()
                    } else {
                        message
                    };
                    engine
                        .resume_nested(
                            &previous,
                            AgentResume::ContinueAfterError { note: Some(note) },
                            ctx,
                            depth,
                            None,
                        )
                        .await
                }
                status => Err(WorkflowError::BuilderInvalid(format!(
                    "{}'s run can't go on (it ended {status:?})",
                    record.handle
                ))),
            }
        }
    }
}

fn paused_error(result: &AgentResult) -> Option<String> {
    if result.status != AgentRunStatus::Paused {
        return None;
    }
    match &result.task().ok()?.current_state {
        arko_agents::TaskState::AwaitingErrorRecoveryApproval { error_message, .. } => {
            Some(error_message.clone())
        }
        _ => None,
    }
}

fn error_news(
    record: &SubagentRecord,
    error: &str,
    workers: Option<&str>,
    result: Option<&AgentResult>,
) -> (String, String) {
    let SubagentRecord { handle, agent, .. } = record;
    let refused = result.and_then(AgentResult::failure_cause)
        == Some(&arko_agents::ErrorRecoveryCause::Refusal);
    let heading = if refused {
        format!("{handle} (agent `{agent}`)'s model refused the task.")
    } else {
        format!("{handle} (agent `{agent}`) stopped with an error:")
    };
    let next = if refused {
        "This run can't continue."
    } else if result.is_some_and(resumable) {
        "message_agent continues it where it stopped."
    } else {
        "Its run can't go on: start a new one if the work is still needed."
    };
    let workers = workers
        .map(|news| format!("\n\n{news}"))
        .unwrap_or_default();
    (heading, format!("{error}{workers}\n\n{next}"))
}

/// Whether a run that ended as `result` can go on with a message.
fn resumable(result: &AgentResult) -> bool {
    match result.status {
        AgentRunStatus::Completed
        | AgentRunStatus::WaitingForInput
        | AgentRunStatus::Interrupted => true,
        AgentRunStatus::Cancelled => {
            !is_superseded(result)
                && !result
                    .stopped_by
                    .as_ref()
                    .is_some_and(StopRecord::is_retired)
        }
        AgentRunStatus::Paused => paused_error(result).is_some(),
        AgentRunStatus::Failed => false,
    }
}

/// Whether a stop of the whole workflow ended run `run_id`, so a resume
/// relaunches it.
fn stopped_with_workflow(ctx: &SharedContext, run_id: Uuid) -> bool {
    recorded_result(ctx, run_id).is_some_and(|result| {
        result
            .stopped_by
            .as_ref()
            .is_some_and(|stop| stop.intent.is_none())
            && result.status != AgentRunStatus::Completed
    })
}

/// Settles the records a checkpoint saved running, by the outcome their
/// runs recorded.
fn settle_restored(
    state: &mut SubagentsSnapshot,
    results: &[AgentResult],
    config: Option<&SubagentsConfig>,
) {
    let mut news = Vec::new();
    for record in &mut state.runs {
        if record.state != SubagentState::Running {
            continue;
        }
        let result = results
            .iter()
            .find(|result| result.agent_run_id == record.run_id);
        record.asking = false;
        if let Some(stop) = record.stop_requested.take() {
            move_to(record, SubagentState::Stopped);
            record.pending = None;
            record.error = Some(stop.reason.clone());
            news.push((
                record.clone(),
                MailKind::Stopped,
                format!(
                    "{} (agent `{}`) stopped: {}.",
                    record.handle, record.agent, stop.reason
                ),
                "message_agent restarts it where it stopped.".to_string(),
            ));
            continue;
        }
        match result.map(|result| (&result.status, result)) {
            Some((AgentRunStatus::Completed, result)) if result.stopped_by.is_none() => {
                move_to(record, SubagentState::Finished);
                record.report = Some(result.summary.clone());
                news.push((
                    record.clone(),
                    MailKind::Report,
                    format!(
                        "{} (agent `{}`) finished. Its report:",
                        record.handle, record.agent
                    ),
                    result.summary.clone(),
                ));
            }
            Some((AgentRunStatus::Cancelled | AgentRunStatus::Completed, result))
                if result.stopped_by.is_some() =>
            {
                move_to(record, SubagentState::Stopped);
                record.error = result.stopped_by.as_ref().map(|stop| stop.reason.clone());
            }
            Some((AgentRunStatus::Failed, result)) => {
                let error = result
                    .error
                    .clone()
                    .unwrap_or_else(|| "its run failed".to_string());
                let (heading, body) = error_news(record, &error, None, Some(result));
                settle_record(record, SubagentState::Failed, None, Some(error));
                news.push((record.clone(), MailKind::Failed, heading, body));
            }
            Some((AgentRunStatus::Paused, result)) => {
                if let Some(error) = paused_error(result) {
                    let (heading, body) = error_news(record, &error, None, Some(result));
                    settle_record(record, SubagentState::Stopped, None, Some(error));
                    news.push((record.clone(), MailKind::Stopped, heading, body));
                } else {
                    move_to(record, SubagentState::Interrupted);
                }
            }
            _ => {
                move_to(record, SubagentState::Interrupted);
            }
        }
    }
    // News the lead never got, so it gets it now.
    for (record, kind, heading, body) in news {
        let delivered = state
            .mail
            .iter()
            .any(|item| item.from == MailSender::Run(record.run_id) && item.kind == kind);
        let result = results
            .iter()
            .find(|result| result.agent_run_id == record.run_id);
        // A run's board state and end report are posted together. If it was
        // still running here, an earlier error report was for a different attempt.
        if delivered
            && !result.is_some_and(|result| {
                matches!(
                    result.status,
                    AgentRunStatus::Paused | AgentRunStatus::Failed
                )
            })
        {
            continue;
        }
        let body = with_note(body, report_note(config, &record, result));
        state.last_mail += 1;
        state.mail.push(MailItem {
            id: state.last_mail,
            to: record.caller_run_id,
            from: MailSender::Run(record.run_id),
            kind,
            heading,
            body,
            at: Utc::now(),
            delivered_at: None,
            file: None,
            resent: false,
            withheld: false,
        });
    }
}

/// What the host's hook says about `record`'s run, if anything.
fn describe(config: &SubagentsConfig, record: &SubagentRecord) -> Option<String> {
    hook_text(config, record, "describing", |hook| hook.describe(record))
}

/// The line the host's hook ends the news of `record`'s run with, if any.
fn report_note(
    config: Option<&SubagentsConfig>,
    record: &SubagentRecord,
    result: Option<&AgentResult>,
) -> Option<String> {
    hook_text(config?, record, "noting the end of", |hook| {
        hook.report_note(record, result)
    })
}

/// `body` with the host's `note` after a blank line, or the note alone when
/// the body is blank.
fn with_note(body: String, note: Option<String>) -> String {
    match note {
        Some(note) if body.trim().is_empty() => note,
        Some(note) => format!("{}\n\n{note}", body.trim_end()),
        None => body,
    }
}

/// What the host's hook says about `record`'s run when `ask` puts the
/// question, trimmed, if it says anything. A hook that panics says nothing.
fn hook_text(
    config: &SubagentsConfig,
    record: &SubagentRecord,
    doing: &str,
    ask: impl FnOnce(&dyn SubagentHook) -> Option<String>,
) -> Option<String> {
    let hook = config.hook.as_ref()?;
    // A bug in the host's text must not end the call that asks for it, such
    // as a start that has launched its run already.
    let text = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ask(hook.as_ref())))
        .unwrap_or_else(|_| {
            log::warn!(
                "The subagent hook panicked {doing} {}, so it adds nothing.",
                record.handle
            );
            None
        })?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// The record a mailbox item to `to` from `from` concerns, the sending
/// subagent's, else the recipient's.
fn about_record(state: &SubagentsSnapshot, from: MailSender, to: Uuid) -> Option<SubagentRecord> {
    let by_id = |id: Uuid| state.runs.iter().find(|run| run.run_id == id).cloned();
    match from {
        MailSender::Run(from) => by_id(from).or_else(|| by_id(to)),
        MailSender::Host => by_id(to),
    }
}

/// The run `id` names, a short id (`r1`) or a run id.
fn find<'a>(state: &'a SubagentsSnapshot, id: &str) -> Option<&'a SubagentRecord> {
    let id = id.trim().trim_matches('`').trim_matches('"');
    state
        .runs
        .iter()
        .find(|run| run.handle.eq_ignore_ascii_case(id) || run.run_id.to_string() == id)
}

fn unknown_run(state: &SubagentsSnapshot, me: Uuid, id: &str) -> String {
    let mine = state
        .runs
        .iter()
        .filter(|run| run.caller_run_id == me)
        .map(|run| run.handle.clone())
        .collect::<Vec<_>>();
    if mine.is_empty() {
        format!("there is no agent run `{id}` of yours")
    } else {
        format!(
            "there is no agent run `{id}` of yours; yours are {}",
            mine.join(", ")
        )
    }
}

/// Whether two subagents of the same lead may message each other.
fn linked(a: &SubagentRecord, b: &SubagentRecord) -> bool {
    a.caller_run_id == b.caller_run_id
        && (a.all_peers
            || b.all_peers
            || a.peers.contains(&b.run_id)
            || b.peers.contains(&a.run_id))
}

fn ordered(a: Uuid, b: Uuid) -> (Uuid, Uuid) {
    if a <= b { (a, b) } else { (b, a) }
}

/// Run ids, from a text with commas or spaces.
pub(crate) fn split_ids(text: &str) -> Vec<String> {
    text.split([',', ' ', '\n'])
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .collect()
}

/// Whether `messages` hold the result of the call that started subagent
/// `handle` (`start_agent`'s "Started r1 (agent ..." or "Queued r1
/// (agent ...").
fn holds_start(messages: &[arko_ai::Message], handle: &str) -> bool {
    let started = format!("Started {handle} (agent ");
    let queued = format!("Queued {handle} (agent ");
    messages.iter().any(|message| {
        message.content.iter().any(|content| match content {
            arko_ai::Content::ToolResult(result) => {
                result.output.contains(&started) || result.output.contains(&queued)
            }
            arko_ai::Content::Text(text) => text.contains(&started) || text.contains(&queued),
            arko_ai::Content::Image(_) => false,
        })
    })
}

/// Whether `task` holds `item`, in its conversation (a context update, a
/// prompt or a tool result), in context it took and hasn't added, or given
/// before its latest handover (its report covers it). The task's records say
/// by the item's id. For context it saved without ids, its text says, as it
/// did before tasks kept ids, and so does a tool result (`wait_for_agents`),
/// which only holds the item with both its markers, so one cut short
/// doesn't count.
fn task_holds(task: &Task, item: &MailItem) -> bool {
    if let (Some(handover), Some(delivered)) = (task.handovers.last(), item.delivered_at)
        && handover.at >= delivered
    {
        return true;
    }
    let holding = task.holding(&format!("mail:{}", item.id));
    if matches!(holding, Holding::Recorded | Holding::Pending) {
        return true;
    }
    let in_results = task.conversation.messages.iter().any(|message| {
        message.content.iter().any(|content| match content {
            arko_ai::Content::ToolResult(result) => item.held_in(&result.output),
            _ => false,
        })
    });
    if in_results || holding != Holding::Unknown {
        return in_results;
    }
    let unknown = task.unidentified_context();
    unknown.pending.iter().any(|text| item.held_in(text))
        || unknown.messages.iter().any(|message| {
            message.role == arko_ai::Role::User
                && message
                    .content
                    .iter()
                    .filter_map(arko_ai::Content::as_text)
                    .any(|text| item.held_in(text))
        })
}

/// Outcome of preparing a live `start_agent` configuration.
enum PreparedStart {
    Ready(Box<AgentConfig>),
    NotStarted(String),
}

/// The request [`SubagentHook::prepare`](super::SubagentHook::prepare) and
/// [`StartContext`](super::StartContext) get for `record`.
fn start_request(workflow_run_id: Uuid, record: &SubagentRecord) -> StartRequest {
    StartRequest {
        workflow_run_id,
        run_id: record.run_id,
        handle: record.handle.clone(),
        agent: record.agent.clone(),
        caller_run_id: record.caller_run_id,
        caller_agent: record.caller_agent.clone(),
        task: record.task.clone(),
        parameters: record.parameters.clone(),
    }
}

/// A subagent's initial prompt, with its task, then who it works for and where,
/// after the host's context when it gives one
/// ([`SubagentsConfig::start_context`]). A lead that is a subagent itself is
/// named by its handle.
fn subagent_prompt(
    board: &Board,
    config: &SubagentsConfig,
    workflow_run_id: Uuid,
    record: &SubagentRecord,
) -> String {
    let context = config
        .start_context
        .as_ref()
        .and_then(|context| context(&start_request(workflow_run_id, record)))
        .filter(|context| !context.trim().is_empty());
    let mut text = match context {
        Some(context) => format!("{}\n\n# Your task\n\n{}", context.trim(), record.task),
        None => record.task.clone(),
    };
    let lead = match board.record(record.caller_run_id) {
        Some(lead) => lead.handle,
        None => format!("agent `{}`", record.caller_agent),
    };
    text.push_str(&format!(
        "\n\n# Working as an agent run\nYou are agent run {}, started by {} (your lead) to carry out the task above while it goes on with its own work. Your report (your complete_task summary) goes to your lead when you finish. Keep it under about 16 KB, and put long detail in a file inside your working directory and give its path. While you work, message_agent with to \"lead\" sends your lead a message (a finding it needs now, or a question only it can answer), and wait_for_agents waits for its answer. Its messages reach you at your next step.",
        record.handle, lead
    ));
    if config.questions_to_lead {
        text.push_str(" A question you ask goes to your lead, which asks the user if it needs to.");
    }
    if record.all_peers {
        text.push_str(
            " You may also message your lead's other agent runs, by their ids (such as r2).",
        );
    } else if let Some(group) = &record.group {
        let peers: Vec<String> = record
            .peers
            .iter()
            .filter_map(|id| board.record(*id))
            .map(|peer| peer.handle)
            .collect();
        if !peers.is_empty() {
            text.push_str(&format!(" You may also message {}.", peers.join(", ")));
        }
        text.push_str(&format!(
            " You are in your lead's group `{group}`. Each agent run your lead starts in it later may message you, and you it, and you're told its id when it joins."
        ));
    } else if !record.peers.is_empty() {
        text.push_str(
            " You may also message the agent runs your lead linked you with, by their ids.",
        );
    }
    text.push_str("\n\n# Where you work\n");
    match record
        .isolated
        .as_ref()
        .and_then(|isolated| isolated.description.clone())
    {
        Some(description) => text.push_str(&description),
        None if record.isolated.is_some() => text.push_str(&format!(
            "You work in `{}`, a workspace of your own.",
            record.workspace.display()
        )),
        None => text.push_str(&format!(
            "You work in `{}`. Other agents may work there too: change only the files your task is about.",
            record.workspace.display()
        )),
    }
    text
}

/// What ends `wait_for_agents` early, from its call's
/// [`TaskContext`](arko_agents::TaskContext), namely a stop, a move to the
/// background, and context arriving. Also whether the caller runs in Claude
/// Code, whose result then has a size limit ([`WAIT_MAIL_BYTES`]).
pub(crate) struct WaitSignals<'a> {
    pub(crate) stop: &'a arko_agents::stop::StopSignal,
    pub(crate) moved: &'a arko_agents::MoveSignal,
    pub(crate) context_arrived: &'a arko_agents::ContextSignal,
    pub(crate) claude_code: bool,
}

/// How a wait that the user moved to the background ends.
pub(crate) const WAIT_MOVED: &str = "The user ended this wait so you can go on with other work. Reports and messages from your agent runs reach you as notes as they come.";

/// How a wait ends when context (a note, a terminal update) arrives for it.
pub(crate) const CONTEXT_ARRIVED: &str =
    "An update for you arrived while you waited. It follows. Wait again if you still need to.";

/// How a wait ends when a note for the agent arrives.
pub(crate) const NOTE_ARRIVED: &str =
    "A note for you arrived while you waited. It follows. Wait again if you still need to.";

/// How a wait that `signal` ended says so. A note the user typed that the
/// runtime handed over but the model hasn't read is a note's arrival.
pub(crate) fn context_arrived_says(signal: &arko_agents::ContextSignal) -> &'static str {
    if signal.note_waits() {
        NOTE_ARRIVED
    } else {
        CONTEXT_ARRIVED
    }
}

/// A wait's items, in bytes, for a caller in Claude Code. With the status
/// lines before them and the line after them that names the senders of the
/// mail left, a result stays under 40,000 bytes. Claude Code replaces an MCP
/// result of over 50,000 characters with a 2 KB preview, and the bytes of a
/// text never count fewer than its characters. Other callers have no limit.
const WAIT_MAIL_BYTES: usize = 39_000;

/// Between a wait's status and its items.
const MAIL_SEPARATOR: &str = "\n\n---\n\n";

/// A wait's result, with the status first (`lead`, if any, and the runs still
/// active), then the items that came, whole, in the order they came. An item
/// that alone is over the `budget` is cut. It ends with who else has
/// mail (`left`) that didn't fit, which stays in the mailbox.
fn wait_result(
    lead: Option<&str>,
    items: &[MailItem],
    still: &[String],
    left: &[String],
    budget: usize,
) -> String {
    let mut text = match lead {
        Some(lead) => format!("{lead} {}", still_running(still)),
        None => still_running(still),
    };
    for item in items {
        text.push_str(MAIL_SEPARATOR);
        text.push_str(&item.text_within(budget));
    }
    if !left.is_empty() {
        text.push_str(&format!(
            "\n\nMail from {} didn't fit here and follows next.",
            handles_in_words(left)
        ));
    }
    text
}

/// Who sent `senders`, once each, in order, a run by its id, `your lead` if
/// it isn't one of the subagents, or `the host`.
fn sender_names(state: &SubagentsSnapshot, senders: &[MailSender]) -> Vec<String> {
    let mut names = Vec::new();
    for sender in senders {
        let name = match sender {
            MailSender::Run(from) => state
                .runs
                .iter()
                .find(|run| run.run_id == *from)
                .map_or("your lead".to_string(), |run| run.handle.clone()),
            MailSender::Host => "the host".to_string(),
        };
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

fn still_running(still: &[String]) -> String {
    match still {
        [] => "None of your agent runs is running now.".to_string(),
        [one] => format!("Still running: {one}."),
        many => format!("Still running: {}.", many.join(", ")),
    }
}

/// Handles in a sentence: `r3`, `r3 and r4`, `r3, r4 and r5`.
fn handles_in_words(handles: &[String]) -> String {
    match handles {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// `for 3m` shows how long a state has lasted.
fn ago(since: chrono::DateTime<Utc>, now: chrono::DateTime<Utc>) -> String {
    let seconds = (now - since).num_seconds().max(0);
    let span = if seconds < 60 {
        format!("{seconds}s")
    } else if seconds < 3600 {
        format!("{}m", seconds / 60)
    } else {
        format!("{}h {}m", seconds / 3600, seconds % 3600 / 60)
    };
    format!("for {span}")
}

/// `text`'s first line, cut to at most `max` bytes.
fn cut(text: &str, max: usize) -> String {
    let line = text.trim().lines().next().unwrap_or_default();
    if line.len() <= max {
        return line.to_string();
    }
    let mut end = max;
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &line[..end])
}

#[cfg(test)]
mod stop_tests {
    use super::*;

    #[tokio::test]
    async fn a_selected_queued_run_stopped_before_launch_stays_stopped() {
        let workspace = crate::test_support::Workspace::new();
        let workflow = crate::Workflow::builder()
            .name("queued-stop")
            .workspace(&workspace.0)
            .llm_client(Arc::new(arko_ai::LLMClient::new()))
            .agent("lead", crate::test_support::agent_config("Lead"))
            .agent("worker", crate::test_support::agent_config("Worker"))
            .workflow_services(
                crate::services::WorkflowServicesConfig::default()
                    .allow_caller("lead")
                    .allow_target("worker"),
            )
            .subagents(SubagentsConfig::default().max_running(1))
            .build()
            .unwrap();
        let ctx = workflow.context();
        let caller = Uuid::new_v4();
        for task in ["First.", "Second."] {
            ctx.subagents
                .start(
                    ctx,
                    caller,
                    "lead",
                    0,
                    &workspace.0,
                    "worker",
                    task,
                    None,
                    false,
                    None,
                    None,
                    BTreeMap::new(),
                )
                .await
                .unwrap();
        }
        let selected = workflow.subagents()[1].clone();
        assert!(workflow.stop_subagent(selected.run_id, StopRequest::operator("cancel queued")));
        // Simulate a place opening after start_queued selected its next run.
        ctx.subagents.state.lock().runs[0].state = SubagentState::Finished;
        ctx.subagents
            .launch_if(ctx, selected.run_id, selected.pending.unwrap(), true);
        assert_eq!(workflow.subagents()[1].state, SubagentState::Stopped);
        assert!(!ctx.subagents.starting.lock().contains_key(&selected.run_id));
    }
}

/// The walks over the subagents' records, which end on records that name
/// each other as lead, as a damaged checkpoint can make them.
#[cfg(test)]
mod record_tests {
    use super::*;
    use crate::test_support::{ResponsesServer, Workspace, agent_config};

    /// A workflow with `count` runs, r1 to r<count>, that never get an
    /// answer from the model, so they stay running. The host leads them all.
    async fn started_runs(count: usize) -> (crate::Workflow, ResponsesServer, Workspace) {
        let server = ResponsesServer::start(|_, _| None).await;
        let workspace = Workspace::new();
        let workflow = crate::Workflow::builder()
            .name("cycle")
            .workspace(&workspace.0)
            .llm_client(Arc::new(server.client()))
            .agent("lead", agent_config("Lead"))
            .agent("worker", agent_config("Worker"))
            .workflow_services(
                crate::services::WorkflowServicesConfig::default()
                    .allow_caller("lead")
                    .allow_caller("worker")
                    .allow_target("worker"),
            )
            .subagents(SubagentsConfig::default().max_depth(3))
            .build()
            .unwrap();
        let ctx = workflow.context();
        let lead = Uuid::new_v4();
        for number in 1..=count {
            let task = format!("Task {number}.");
            ctx.subagents
                .start(
                    ctx,
                    lead,
                    "lead",
                    0,
                    &workspace.0,
                    "worker",
                    &task,
                    None,
                    false,
                    None,
                    None,
                    BTreeMap::new(),
                )
                .await
                .unwrap();
        }
        (workflow, server, workspace)
    }

    /// r1 and r2 that lead each other.
    async fn runs_that_lead_each_other() -> (crate::Workflow, ResponsesServer, Workspace) {
        let (workflow, server, workspace) = started_runs(2).await;
        {
            let mut state = workflow.context().subagents.state.lock();
            let (first, second) = (state.runs[0].run_id, state.runs[1].run_id);
            state.runs[0].caller_run_id = second;
            state.runs[1].caller_run_id = first;
        }
        (workflow, server, workspace)
    }

    /// Runs `work` on a thread of its own, and fails if it doesn't return.
    fn returns<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(work());
        });
        receiver
            .recv_timeout(Duration::from_secs(10))
            .expect("the walk over the records returned")
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn stop_agent_on_a_cycle_returns() {
        let (workflow, _server, _workspace) = runs_that_lead_each_other().await;
        let ctx = workflow.context().clone();
        let first = workflow.subagents()[0].run_id;
        let second = workflow.subagents()[1].run_id;
        let handle = tokio::runtime::Handle::current();
        let walked = ctx.clone();
        let descendants = returns(move || walked.subagents.active_descendants(first));
        assert_eq!(descendants, ["r2"]);
        let stopped =
            returns(move || handle.block_on(ctx.subagents.stop(&ctx, second, "r1", "", false)));
        assert!(stopped.unwrap().starts_with("r1 is stopping"));
    }

    /// Two interrupted runs that lead each other have no lead that runs
    /// again, so a resume stops both.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_resume_of_a_cycle_stops_its_runs() {
        let (workflow, _server, _workspace) = runs_that_lead_each_other().await;
        let ctx = workflow.context().clone();
        {
            let mut state = ctx.subagents.state.lock();
            for run in &mut state.runs {
                run.state = SubagentState::Interrupted;
            }
        }
        let resumed = returns(move || ctx.subagents.resume_all(&ctx));
        assert!(resumed.is_empty(), "{resumed:?}");
        assert!(
            workflow
                .subagents()
                .iter()
                .all(|run| run.state == SubagentState::Stopped)
        );
    }

    /// A lead that is queued when the workflow resumes is relaunched only if
    /// its own lead is, so the subagents under it are not judged by it
    /// running.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_queued_lead_that_is_not_relaunched_leaves_its_subagents_orphans() {
        let (workflow, _server, _workspace) = started_runs(3).await;
        let ctx = workflow.context().clone();
        {
            let mut state = ctx.subagents.state.lock();
            let second = state.runs[1].run_id;
            // r1 failed, r2 (its subagent) is queued and r3 (r2's) was running.
            state.runs[1].caller_run_id = state.runs[0].run_id;
            state.runs[2].caller_run_id = second;
            state.runs[0].state = SubagentState::Failed;
            state.runs[1].state = SubagentState::Queued;
            state.runs[1].pending = Some(PendingLaunch::Resume {
                message: String::new(),
            });
            state.runs[2].state = SubagentState::Interrupted;
        }
        let resumed = ctx.subagents.resume_all(&ctx);
        assert!(resumed.is_empty(), "{resumed:?}");
        let states = workflow
            .subagents()
            .iter()
            .map(|run| run.state)
            .collect::<Vec<_>>();
        assert_eq!(
            states,
            [
                SubagentState::Failed,
                SubagentState::Stopped,
                SubagentState::Stopped
            ]
        );
    }

    /// The words of a stop that a run's lead caused are kept only until the
    /// run ends.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_words_of_a_stop_for_the_lead_end_with_the_run() {
        let (workflow, _server, _workspace) = started_runs(1).await;
        let ctx = workflow.context().clone();
        let run = workflow.subagents()[0].run_id;
        let words = "its lead r9 was stopped";
        let stopped = ctx.subagents.request_stop(
            &ctx,
            run,
            StopRequest::operator(words),
            StopOrigin::Lead(words.to_string()),
        );
        assert_eq!(stopped, Some(true));
        assert_eq!(ctx.subagents.lead_stops.lock().len(), 1);
        crate::subagents::tests::until(|| workflow.subagents()[0].state == SubagentState::Stopped)
            .await;
        assert!(ctx.subagents.lead_stops.lock().is_empty());
        assert_eq!(workflow.subagents()[0].error.as_deref(), Some(words));
    }
}

/// A run that changes between a resume's choice of the runs it stops as
/// orphans and their stop.
#[cfg(test)]
mod orphan_stop_tests {
    use super::super::tests::{
        HeldFolders, bodies_of, builder, finished_isolated_run, until, within,
    };
    use super::*;
    use crate::persistence::PersistenceConfig;
    use crate::test_support::Workspace;

    /// Makes r1 an interrupted subagent of a lead that finished, as a resume
    /// finds it, and returns that lead and the orphans the resume stops.
    fn orphan_of_a_finished_lead(ctx: &SharedContext) -> (Uuid, Vec<SubagentRecord>) {
        let lead = Uuid::new_v4();
        {
            let mut state = ctx.subagents.state.lock();
            let mut record = state.runs[0].clone();
            record.run_id = lead;
            record.handle = "r2".to_string();
            record.isolated = None;
            record.state = SubagentState::Finished;
            state.runs[0].caller_run_id = lead;
            state.runs[0].state = SubagentState::Interrupted;
            state.runs.push(record);
        }
        let interrupted = ctx
            .subagents
            .records()
            .into_iter()
            .filter(|run| run.state == SubagentState::Interrupted)
            .collect();
        let (relaunched, orphans) = ctx.subagents.split_orphans(interrupted);
        assert!(relaunched.is_empty());
        assert_eq!(orphans.len(), 1);
        (lead, orphans)
    }

    /// A run whose workspace is removed after it was chosen stays closed,
    /// also once the workflow resumes from a checkpoint, so the host can't
    /// continue it in the removed workspace.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_run_closed_after_it_was_chosen_as_an_orphan_stays_closed() {
        let workspace = Workspace::new();
        let run_dir = workspace.0.join(".run");
        let provider = Arc::new(HeldFolders {
            root: workspace.0.join("isolated"),
            ..HeldFolders::default()
        });
        let (workflow, server) =
            finished_isolated_run(&workspace, provider.clone(), Some(&run_dir)).await;
        let ctx = workflow.context();
        let run = workflow.subagents()[0].clone();
        let previous = workflow.agent_result(run.run_id).unwrap();
        let (lead, orphans) = orphan_of_a_finished_lead(ctx);
        provider.go_on.notify_one();
        within(ctx.subagents.stop(ctx, lead, "r1", "", true))
            .await
            .unwrap();
        for orphan in orphans {
            ctx.subagents.stop_orphan(ctx, orphan);
        }
        let state = ctx.subagents.record(run.run_id).unwrap().state;
        workflow.checkpoint().await.unwrap();
        drop(workflow);

        let latest = std::fs::read_to_string(run_dir.join("latest-checkpoint")).unwrap();
        let resumed = builder(
            &server,
            &workspace,
            SubagentsConfig::default().workspace_provider(provider),
        )
        .persistence(PersistenceConfig::new(&run_dir))
        .resume_from(run_dir.join(latest.trim()))
        .build()
        .unwrap();
        let continued = within(resumed.continue_agent(&previous, "More.")).await;
        assert!(
            state == SubagentState::Closed && continued.is_err(),
            "the run was {state:?} once the orphans were stopped, and after a resume it was continued in its removed workspace: {:?}",
            continued.as_ref().map(|result| &result.status)
        );
        assert_eq!(bodies_of(&server, "r1").len(), 1, "r1 made no request");
    }

    /// A run a message started after it was chosen goes on, and its lead
    /// isn't told that it stopped.
    #[tokio::test]
    async fn a_run_started_after_it_was_chosen_as_an_orphan_goes_on() {
        let workspace = Workspace::new();
        let provider = Arc::new(HeldFolders {
            root: workspace.0.join("isolated"),
            ..HeldFolders::default()
        });
        let (workflow, server) = finished_isolated_run(&workspace, provider, None).await;
        let ctx = workflow.context().clone();
        let run = workflow.subagents()[0].clone();
        let (lead, orphans) = orphan_of_a_finished_lead(&ctx);
        // The message launches it, and its driver starts at the next await.
        workflow
            .message_subagent("r1", "More.", "Your lead sent you a message:", "")
            .unwrap();
        for orphan in orphans {
            ctx.subagents.stop_orphan(&ctx, orphan);
        }
        let state = ctx.subagents.record(run.run_id).unwrap().state;
        let told = ctx
            .subagents
            .pending(lead)
            .iter()
            .any(|item| item.kind == MailKind::Stopped);
        assert!(
            state == SubagentState::Running && !told,
            "the run a message started is {state:?}, and its lead was told it stopped: {told}"
        );
        until(|| bodies_of(&server, "r1").len() == 2).await;
    }

    /// A removal that fails after its run was chosen leaves the run as it
    /// was, so the host can continue it in its workspace.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_failed_removal_after_its_run_was_chosen_as_an_orphan_opens_it_again() {
        let workspace = Workspace::new();
        let provider = Arc::new(HeldFolders {
            root: workspace.0.join("isolated"),
            fails: true,
            ..HeldFolders::default()
        });
        let (workflow, _server) = finished_isolated_run(&workspace, provider.clone(), None).await;
        let ctx = workflow.context().clone();
        let run = workflow.subagents()[0].clone();
        let previous = workflow.agent_result(run.run_id).unwrap();
        let (lead, orphans) = orphan_of_a_finished_lead(&ctx);
        let removal = tokio::spawn({
            let ctx = ctx.clone();
            async move { ctx.subagents.stop(&ctx, lead, "r1", "", true).await }
        });
        within(provider.removing.notified()).await;
        for orphan in orphans {
            ctx.subagents.stop_orphan(&ctx, orphan);
        }
        provider.go_on.notify_one();
        let removed = within(removal).await.unwrap();
        assert!(
            removed
                .as_ref()
                .is_err_and(|error| error.contains("aren't committed")),
            "{removed:?}"
        );
        let state = ctx.subagents.record(run.run_id).unwrap().state;
        let continued = within(workflow.continue_agent(&previous, "More.")).await;
        assert!(
            state == SubagentState::Interrupted && continued.is_ok(),
            "the removal failed, and the run is {state:?} and its continuation {:?}",
            continued
                .as_ref()
                .map(|result| &result.status)
                .map_err(ToString::to_string)
        );
    }
}

/// The news of a run a checkpoint saved running.
#[cfg(test)]
mod restore_tests {
    use super::*;

    /// The host's line follows the body after a blank line, and stands alone
    /// after a blank body.
    #[test]
    fn a_line_follows_a_body_after_a_blank_line() {
        let note = || Some("r1 used 12 tokens.".to_string());
        assert_eq!(
            with_note("Done.\n".into(), note()),
            "Done.\n\nr1 used 12 tokens."
        );
        assert_eq!(with_note(" \n".into(), note()), "r1 used 12 tokens.");
        assert_eq!(with_note("Done.\n".into(), None), "Done.\n");
    }

    /// A run that was being stopped when the checkpoint was saved is
    /// settled as stopped, and its news ends with the host's line.
    #[test]
    fn the_news_of_a_restored_run_ends_with_the_hosts_line() {
        let now = Utc::now();
        let record = SubagentRecord {
            run_id: Uuid::new_v4(),
            handle: "r1".into(),
            agent: "worker".into(),
            caller_run_id: Uuid::new_v4(),
            caller_agent: "lead".into(),
            depth: 1,
            task: "Work.".into(),
            workspace: PathBuf::new(),
            isolated: None,
            parameters: BTreeMap::new(),
            peers: Vec::new(),
            all_peers: false,
            group: None,
            state: SubagentState::Running,
            created: now,
            since: now,
            report: None,
            error: None,
            pending: None,
            stopped_by_caller: None,
            stop_requested: Some(StopRecord {
                kind: StopKind::Operator,
                reason: "maintenance".into(),
                timestamp: now,
                intent: None,
            }),
            asking: false,
            detached: false,
        };
        let snapshot = SubagentsSnapshot {
            runs: vec![record],
            ..SubagentsSnapshot::default()
        };
        let config = SubagentsConfig::default().hook(Arc::new(crate::subagents::tests::Noting));
        let board = Board::new(Some(config), Some(snapshot), &[], Uuid::new_v4(), None);
        let mail = board.snapshot().unwrap().mail;
        assert_eq!(mail.len(), 1);
        assert_eq!(
            mail[0].body,
            "message_agent restarts it where it stopped.\n\nr1 used 12 tokens (Stopped, no result)."
        );
    }
}

/// What a context update takes of the mail, within a limit of characters.
#[cfg(test)]
mod update_tests {
    use super::*;

    /// A board holding one unread message to `run` for each of `bodies`.
    fn board_with(bodies: &[String], run: Uuid) -> Board {
        let mail = bodies
            .iter()
            .enumerate()
            .map(|(index, body)| MailItem {
                id: index as u64 + 1,
                to: run,
                from: MailSender::Host,
                kind: MailKind::Message,
                heading: "A message from the host:".into(),
                body: body.clone(),
                at: Utc::now(),
                delivered_at: None,
                file: None,
                withheld: false,
                resent: false,
            })
            .collect();
        let snapshot = SubagentsSnapshot {
            mail,
            ..SubagentsSnapshot::default()
        };
        Board::new(None, Some(snapshot), &[], Uuid::new_v4(), None)
    }

    /// An update takes the mail up to about `UPDATE_MAX_MAIL_BYTES`, whole
    /// and in order, with the count of the items that follow, and those
    /// come with the next update.
    #[test]
    fn items_past_the_updates_bytes_wait_for_the_next_update() {
        let run = Uuid::new_v4();
        let bodies = ["a", "b", "c", "d"]
            .map(|letter| letter.repeat(15_000))
            .to_vec();
        let board = board_with(&bodies, run);
        let (text, ids) = board.update(run).unwrap();
        assert_eq!(ids, ["mail:1", "mail:2", "mail:3"]);
        assert!(bodies[..3].iter().all(|body| text.contains(body)));
        assert!(
            text.contains("(1 more item follows"),
            "{}",
            &text[text.len() - 80..]
        );
        let (text, ids) = board.update(run).unwrap();
        assert_eq!(ids, ["mail:4"]);
        assert!(text.contains(&bodies[3]));
        assert!(board.update(run).is_none());
    }

    /// The task's records say whether it holds an item, by its id, one whose
    /// rest is pending, or recorded too. A task saved before tasks kept ids
    /// holds what its text holds whole, and a tool result holds an item only
    /// with both its markers.
    #[test]
    fn a_task_holds_an_item_by_its_records_or_its_old_text() {
        let run = Uuid::new_v4();
        let item = board_with(&["x".repeat(12_000)], run)
            .snapshot()
            .unwrap()
            .mail[0]
            .clone();
        let id = format!("mail:{}", item.id);
        let config = arko_agents::AgentConfig::builder(
            "worker".into(),
            "Worker".into(),
            arko_agents::AgentLLMConfig {
                model: arko_ai::Model::anthropic_claude_opus_5_5(),
                generation_config: arko_ai::GenerationConfig::default(),
            },
        )
        .role_description("Works.".into())
        .instructions("Test only.".into())
        .build()
        .unwrap();
        let mut task = Task::new(config, "Work.".into(), std::env::temp_dir(), None);
        task.conversation
            .add_user_message("# Workflow context update\n\nThe first part.");
        assert!(!task_holds(&task, &item));
        let mut rest = arko_agents::PendingContext::new(
            arko_agents::PendingKind::Context,
            item.excerpt(),
            vec![id.clone()],
        );
        rest.given = 100;
        task.queue_context(rest);
        assert!(task_holds(&task, &item));
        task.pending_context_injections.clear();
        assert!(!task_holds(&task, &item), "its first part alone");
        task.conversation
            .add_user_message("# Workflow context update\n\nThe rest.");
        task.record_held_ids(1, vec![id.clone()]);
        assert!(task_holds(&task, &item));
        // Saved before ids, with its text whole.
        let mut old = task.clone();
        old.context_records.clear();
        old.context_records_from = None;
        assert!(!task_holds(&old, &item));
        old.conversation.add_user_message(&format!(
            "# Workflow context update\n\n- {}",
            item.excerpt()
        ));
        assert!(task_holds(&old, &item));
        // Saved before ids, then numbered and recorded since. No hook
        // splits it, so its 12 KB are whole in one message.
        let mut json = serde_json::to_value(&old).unwrap();
        json["conversation"]["messages"] = serde_json::to_value(vec![arko_ai::Message::new_user(
            &format!("# Workflow context update\n\n- {}", item.excerpt()),
        )])
        .unwrap();
        json["context_records"] = serde_json::json!([{"message": 0, "parts": [{"item": 1, "unidentified": true, "last": true}]}]);
        json["context_records_from"] = serde_json::json!(0);
        let recorded: Task = serde_json::from_value(json).unwrap();
        assert_eq!(recorded.holding(&id), Holding::Unknown);
        assert!(task_holds(&recorded, &item));
        // A result cut short doesn't hold it.
        let mut cut = task.clone();
        cut.context_records.clear();
        cut.conversation
            .messages
            .push(arko_ai::Message::new_user_with_contents(vec![
                arko_ai::Content::ToolResult(arko_ai::ToolResult::new(
                    None,
                    "wait_for_agents",
                    &item.excerpt()[..200],
                )),
            ]));
        assert!(!task_holds(&cut, &item));
    }
}

/// Runs started at the same time in one group.
#[cfg(test)]
mod group_tests {
    use super::super::tests::{builder, serve, wait};
    use super::*;

    /// Two runs started at once in one group are linked both ways, and the
    /// one recorded first, which is already at work or queued, is told of
    /// the other, so neither depends on which started first.
    #[tokio::test]
    async fn runs_started_at_once_in_a_group_find_each_other() {
        let server = serve(vec![("r1", vec![wait()]), ("r2", vec![wait()])]).await;
        let workspace = crate::test_support::Workspace::new();
        let workflow = builder(&server, &workspace, SubagentsConfig::default())
            .build()
            .unwrap();
        let ctx = workflow.context();
        let caller = Uuid::new_v4();
        let start = |task: &'static str| {
            ctx.subagents.start(
                ctx,
                caller,
                "lead",
                0,
                &workspace.0,
                "worker",
                task,
                None,
                false,
                None,
                Some("team"),
                BTreeMap::new(),
            )
        };
        let (first, second) = tokio::join!(start("First."), start("Second."));
        let results = [first.unwrap(), second.unwrap()];
        assert!(
            results
                .iter()
                .any(|text| text.contains("It's the first in group `team`.")),
            "{results:?}"
        );
        let runs = workflow.subagents();
        assert_eq!(runs[0].peers, vec![runs[1].run_id]);
        assert_eq!(runs[1].peers, vec![runs[0].run_id]);
        let state = ctx.subagents.state.lock();
        let told: Vec<_> = state
            .mail
            .iter()
            .filter(|item| item.heading.contains("joined your group `team`."))
            .collect();
        assert_eq!(told.len(), 1, "{told:?}");
        assert_eq!(told[0].to, runs[0].run_id);
        assert!(told[0].heading.starts_with(&runs[1].handle));
    }
}

/// A closed run stays closed whatever the board does with it next.
#[cfg(test)]
mod closed_stays_closed_tests {
    use super::super::tests::{HeldFolders, finished_isolated_run, within};
    use super::*;
    use crate::test_support::{ResponsesServer, Workspace};

    /// A workflow whose run r1 finished and had its workspace removed.
    async fn closed_run(workspace: &Workspace) -> (crate::Workflow, ResponsesServer) {
        let provider = Arc::new(HeldFolders {
            root: workspace.0.join("isolated"),
            ..HeldFolders::default()
        });
        let (workflow, server) = finished_isolated_run(workspace, provider.clone(), None).await;
        let ctx = workflow.context();
        let lead = workflow.subagents()[0].caller_run_id;
        provider.go_on.notify_one();
        within(ctx.subagents.stop(ctx, lead, "r1", "", true))
            .await
            .unwrap();
        assert_eq!(workflow.subagents()[0].state, SubagentState::Closed);
        (workflow, server)
    }

    /// The board's launch leaves a closed run closed.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_launch_leaves_a_closed_run_closed() {
        let workspace = Workspace::new();
        let (workflow, _server) = closed_run(&workspace).await;
        let ctx = workflow.context();
        let run = workflow.subagents()[0].clone();
        ctx.subagents.launch(
            ctx,
            run.run_id,
            PendingLaunch::Resume {
                message: String::new(),
            },
        );
        assert_eq!(workflow.subagents()[0], run);
    }

    /// The end of a run settled on a closed record leaves it as it is.
    #[tokio::test(flavor = "multi_thread")]
    async fn settling_a_run_leaves_a_closed_record_as_it_is() {
        let workspace = Workspace::new();
        let (workflow, _server) = closed_run(&workspace).await;
        let ctx = workflow.context();
        let run = workflow.subagents()[0].clone();
        {
            let mut state = ctx.subagents.state.lock();
            let record = state
                .runs
                .iter_mut()
                .find(|record| record.run_id == run.run_id)
                .unwrap();
            settle_record(
                record,
                SubagentState::Finished,
                Some("Done again.".to_string()),
                None,
            );
        }
        assert_eq!(workflow.subagents()[0], run);
    }
}

#[cfg(test)]
mod launch_result_tests {
    use super::super::tests::{HeldFolders, finished_isolated_run, within};
    use super::*;
    use crate::test_support::Workspace;

    fn resume() -> PendingLaunch {
        PendingLaunch::Resume {
            message: String::new(),
        }
    }

    /// A launch says whether it launched or queued the run.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_launch_says_whether_it_launched() {
        let workspace = Workspace::new();
        let provider = Arc::new(HeldFolders {
            root: workspace.0.join("isolated"),
            ..HeldFolders::default()
        });
        let (workflow, _server) = finished_isolated_run(&workspace, provider.clone(), None).await;
        let ctx = workflow.context().clone();
        let run = workflow.subagents()[0].clone();
        assert!(!ctx.subagents.launch(&ctx, Uuid::new_v4(), resume()));
        provider.go_on.notify_one();
        within(ctx.subagents.stop(&ctx, run.caller_run_id, "r1", "", true))
            .await
            .unwrap();
        assert!(!ctx.subagents.launch(&ctx, run.run_id, resume()), "closed");
        let (workflow, _server) = finished_isolated_run(&workspace, provider, None).await;
        let ctx = workflow.context().clone();
        let run = workflow.subagents()[0].clone();
        assert!(ctx.subagents.launch(&ctx, run.run_id, resume()), "open");
        assert!(!ctx.subagents.launch(&ctx, run.run_id, resume()), "running");
    }
}
