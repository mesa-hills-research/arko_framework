//! End-to-end tests for background subagents against the local model server.
//! Covers startup, reports at turn boundaries and during waits, two-way
//! messaging, queues, and stops. Also checks isolation, per-run workspaces,
//! questions, receipts, and checkpoints.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use arko_agents::{TaskContext, Tool, ToolDefinition, ToolError, ToolTypeDetails};
use serde_json::{Value, json};

use super::*;
use crate::persistence::PersistenceConfig;
use crate::services::WorkflowServicesConfig;
use crate::test_support::{
    ResponsesServer, Workspace, agent_config, complete_turn, tool_call_turn,
};
use crate::workflow::result::AgentRunStatus;
use crate::{Workflow, WorkflowBuilder};

/// A model turn, the tool it calls and its arguments.
pub(super) type Step = (&'static str, Value);

/// Which conversation a request belongs to, a subagent's (`r1`, `r2`, ...)
/// or the lead's.
pub(super) fn role(body: &str) -> String {
    for n in 1..10 {
        if body.contains(&format!("You are agent run r{n},")) {
            return format!("r{n}");
        }
    }
    "lead".to_string()
}

/// How many tool results a request sends, the turn its conversation is at.
pub(super) fn turn(body: &str) -> usize {
    body.matches("\"function_call_output\"").count()
}

/// A server that answers each conversation from its script, turn by turn,
/// and completes it (`<role> done`) once the script is over.
pub(super) async fn serve(scripts: Vec<(&'static str, Vec<Step>)>) -> ResponsesServer {
    let scripts: HashMap<String, Vec<Step>> = scripts
        .into_iter()
        .map(|(role, steps)| (role.to_string(), steps))
        .collect();
    ResponsesServer::start(move |_, body| {
        let role = role(body);
        let turn = turn(body);
        let id = format!("{role}_{turn}");
        Some(match scripts.get(&role).and_then(|steps| steps.get(turn)) {
            Some((tool, arguments)) => tool_call_turn(&id, tool, arguments.clone()),
            None => tool_call_turn(
                &id,
                "complete_task",
                json!({ "summary": format!("{role} done") }),
            ),
        })
    })
    .await
}

pub(super) fn builder(
    server: &ResponsesServer,
    workspace: &Workspace,
    config: SubagentsConfig,
) -> WorkflowBuilder {
    builder_with(server, workspace, config, agent_config("Worker"))
}

/// [`builder`] with agent `worker` configured as `worker`.
pub(super) fn builder_with(
    server: &ResponsesServer,
    workspace: &Workspace,
    config: SubagentsConfig,
    worker: AgentConfig,
) -> WorkflowBuilder {
    Workflow::builder()
        .name("subagents-test")
        .workspace(&workspace.0)
        .llm_client(Arc::new(server.client()))
        .agent("lead", agent_config("Lead"))
        .agent("worker", worker)
        .workflow_services(
            WorkflowServicesConfig::default()
                .allow_caller("lead")
                .allow_target("worker"),
        )
        .subagents(config)
}

pub(super) async fn within<T>(future: impl std::future::Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(30), future)
        .await
        .expect("in time")
}

/// Waits until `done` holds.
pub(super) async fn until(mut done: impl FnMut() -> bool) {
    within(async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
}

/// The requests of conversation `role`, in order.
pub(super) fn bodies_of(server: &ResponsesServer, of: &str) -> Vec<String> {
    server
        .bodies()
        .into_iter()
        .filter(|body| role(body) == of)
        .collect()
}

/// The tool result a conversation's request carries for its call at turn
/// `turn` (whose id is `<role>_<turn>`).
pub(super) fn result_of(body: &str, of: &str, turn: usize) -> String {
    let body: Value = serde_json::from_str(body).unwrap();
    body["input"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| {
            item["type"] == "function_call_output" && item["call_id"] == format!("call_{of}_{turn}")
        })
        .and_then(|item| item["output"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// The names of the tools a request offers.
pub(super) fn offered(body: &str) -> Vec<String> {
    let body: Value = serde_json::from_str(body).unwrap();
    body["tools"]
        .as_array()
        .map(|tools| {
            tools
                .iter()
                .filter_map(|tool| tool["name"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// A tool that waits until the test opens it, or the task's stop signal
/// fires.
#[derive(Debug, Default)]
pub(super) struct Gate {
    pub(super) started: tokio::sync::Notify,
    pub(super) open: tokio::sync::Notify,
    pub(super) calls: AtomicUsize,
}

#[async_trait::async_trait]
impl Tool for Gate {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "gate".to_string(),
            description: "Waits.".to_string(),
            output_based_example: None,
            parameters: vec![],
            parallel_safe: false,
            tool_type_details: ToolTypeDetails::DeveloperDefined,
            read_only: false,
            raw_json_schema_override: None,
        }
    }

    async fn execute(
        &self,
        context: &TaskContext<'_>,
        _params: HashMap<String, Value>,
    ) -> Result<String, ToolError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.started.notify_one();
        tokio::select! {
            _ = self.open.notified() => Ok("opened".to_string()),
            _ = context.stop.stopping() => Ok("stopped".to_string()),
        }
    }
}

/// A tool that answers with the directory it was called in.
#[derive(Debug)]
struct Where;

#[async_trait::async_trait]
impl Tool for Where {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "where".to_string(),
            description: "Says where.".to_string(),
            output_based_example: None,
            parameters: vec![],
            parallel_safe: false,
            tool_type_details: ToolTypeDetails::DeveloperDefined,
            read_only: false,
            raw_json_schema_override: None,
        }
    }

    async fn execute(
        &self,
        context: &TaskContext<'_>,
        _params: HashMap<String, Value>,
    ) -> Result<String, ToolError> {
        Ok(format!(
            "here: {}",
            context.current_working_directory.display()
        ))
    }
}

pub(super) fn start(task: &str) -> Step {
    ("start_agent", json!({ "agent": "worker", "task": task }))
}

pub(super) fn wait() -> Step {
    ("wait_for_agents", json!({}))
}

pub(super) fn complete(summary: &str) -> Step {
    ("complete_task", json!({ "summary": summary }))
}

/// `start_agent` returns a run id at once while the subagent works, and
/// `wait_for_agents` returns its report itself. The report's costs are in
/// the workflow's ledger, and the subagent isn't a host run to recover.
#[tokio::test]
async fn a_start_returns_at_once_and_a_wait_returns_the_report() {
    let server = serve(vec![
        ("lead", vec![start("Count the files."), wait()]),
        ("r1", vec![complete("There are 3 files.")]),
    ])
    .await;
    let workspace = Workspace::new();
    let workflow = builder(&server, &workspace, SubagentsConfig::default())
        .build()
        .unwrap();
    let mut events = workflow.subscribe_subagents();
    let result = within(workflow.run_agent("lead", "Delegate the count."))
        .await
        .unwrap();
    assert_eq!(result.summary, "lead done");

    let lead = bodies_of(&server, "lead");
    let started = result_of(&lead[1], "lead", 0);
    assert!(
        started.starts_with("Started r1 (agent `worker`)."),
        "{started}"
    );
    let waited = result_of(&lead[2], "lead", 1);
    assert!(
        waited.contains("[mail 1] r1 (agent `worker`) finished. Its report:\n\nThere are 3 files."),
        "{waited}"
    );
    let worker = &bodies_of(&server, "r1")[0];
    assert!(worker.contains("Count the files."));
    assert!(worker.contains("started by agent `lead` (your lead)"));
    assert!(worker.contains("Keep it under about 16 KB, and put long detail in a file inside your working directory and give its path"));
    // The lead may start runs and use the blocking tool, and the subagent
    // talks with its lead only.
    let lead_tools = offered(&lead[0]);
    for tool in [
        "start_agent",
        "message_agent",
        "wait_for_agents",
        "list_agents",
        "stop_agent",
        "link_agents",
        "run_workflow_agent",
    ] {
        assert!(
            lead_tools.contains(&tool.to_string()),
            "{tool}: {lead_tools:?}"
        );
    }
    let worker_tools = offered(worker);
    assert!(worker_tools.contains(&"message_agent".to_string()));
    assert!(worker_tools.contains(&"wait_for_agents".to_string()));
    for tool in ["start_agent", "run_workflow_agent", "stop_agent"] {
        assert!(
            !worker_tools.contains(&tool.to_string()),
            "{tool}: {worker_tools:?}"
        );
    }

    let records = workflow.subagents();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].state, SubagentState::Finished);
    assert_eq!(records[0].report.as_deref(), Some("There are 3 files."));
    assert_eq!(records[0].caller_run_id, result.agent_run_id);
    let ledger = workflow.cost_ledger();
    assert!(
        ledger.entries.iter().any(|entry| matches!(
            &entry.source,
            crate::budget::CostSource::Agent { agent_name, .. } if agent_name == "worker"
        )),
        "{:?}",
        ledger.entries
    );
    assert!(workflow.interrupted_runs().is_empty());
    let mut kinds = Vec::new();
    while let Ok(event) = events.try_recv() {
        kinds.push(event.kind);
    }
    assert!(matches!(kinds[0], SubagentEventKind::Started));
    assert!(kinds.iter().any(|kind| matches!(kind, SubagentEventKind::Finished { summary } if summary == "There are 3 files.")));
    assert!(kinds.iter().any(
        |kind| matches!(kind, SubagentEventKind::Delivered { mail_ids, .. } if mail_ids == &[1])
    ));
}

/// The result is recorded before the lead receives news of completion. It
/// must contain the latest request the run announced because hosts use that
/// timestamp to track prompt-cache lifetime. Check both the first completion
/// and the end of the continuation.
#[tokio::test]
async fn a_subagent_s_end_is_told_with_its_latest_request_recorded() {
    let server = serve(vec![
        ("lead", vec![start("Paint it."), complete("Started it.")]),
        (
            "r1",
            vec![complete("Painted it blue."), complete("Painted it red.")],
        ),
    ])
    .await;
    let workspace = Workspace::new();
    let workflow = Arc::new(
        builder(&server, &workspace, SubagentsConfig::default())
            .build()
            .unwrap(),
    );
    let mut requests = workflow.subscribe_events_lossless();
    let mut events = workflow.subscribe_subagents();
    let watcher = tokio::spawn({
        let workflow = workflow.clone();
        async move {
            let mut told = Vec::new();
            while let Ok(event) = events.recv().await {
                if matches!(event.kind, SubagentEventKind::Finished { .. }) {
                    let result = workflow.agent_result(event.run_id).unwrap();
                    told.push((event.run_id, result.info().latest_request.clone()));
                    if told.len() == 2 {
                        break;
                    }
                }
            }
            told
        }
    });
    within(workflow.run_agent("lead", "Delegate."))
        .await
        .unwrap();
    until(|| workflow.subagents()[0].state == SubagentState::Finished).await;
    workflow
        .message_subagent(
            "r1",
            "Now make it red.",
            "The user sent you a message:",
            "The user messaged r1 (a copy for you):",
        )
        .unwrap();
    let told = within(watcher).await.unwrap();
    let run = told[0].0;
    let mut sent = Vec::new();
    while let Some(event) = requests.try_recv() {
        if let (true, arko_agents::AgentEvent::ModelRequestStarted { sent_at, .. }) =
            (event.agent_run_id == run, &event.event)
        {
            sent.push(sent_at.unwrap());
        }
    }
    // One request each time, its first end, then its continuation's.
    assert_eq!(sent.len(), 2, "{sent:?}");
    for ((_, record), sent) in told.iter().zip(&sent) {
        assert_eq!(record.latest().map(|request| request.sent_at), Some(*sent));
    }
}

/// A report reaches a lead that is busy at its next turn boundary, in its
/// context update, which `ContextInjected` reports with the item's id.
#[tokio::test]
async fn a_report_reaches_a_running_lead_at_its_next_step() {
    let server = serve(vec![
        ("lead", vec![start("Look around."), ("gate", json!({}))]),
        ("r1", vec![complete("Looked.")]),
    ])
    .await;
    let workspace = Workspace::new();
    let gate = Arc::new(Gate::default());
    let workflow = Arc::new(
        builder(&server, &workspace, SubagentsConfig::default())
            .agent_tool("lead", gate.clone())
            .build()
            .unwrap(),
    );
    let mut agent_events = workflow.subscribe_events();
    let run = tokio::spawn({
        let workflow = workflow.clone();
        async move { workflow.run_agent("lead", "Delegate.").await }
    });
    within(gate.started.notified()).await;
    until(|| {
        workflow
            .subagents()
            .first()
            .is_some_and(|run| run.state == SubagentState::Finished)
    })
    .await;
    gate.open.notify_one();
    let result = within(run).await.unwrap().unwrap();
    assert_eq!(result.summary, "lead done");
    let lead = bodies_of(&server, "lead");
    let last = lead.last().unwrap();
    assert!(
        last.contains("# Workflow context update")
            && last.contains("[mail 1] r1 (agent `worker`) finished. Its report:\\n  Looked."),
        "{last}"
    );
    let mut receipts = Vec::new();
    while let Ok(event) = agent_events.try_recv() {
        if let arko_agents::AgentEvent::ContextInjected { ids, .. } = event.event
            && event.agent_run_id == result.agent_run_id
        {
            receipts.push(ids);
        }
    }
    assert!(
        receipts
            .iter()
            .any(|ids| ids.contains(&"mail:1".to_string())),
        "{receipts:?}"
    );
    assert!(workflow.pending_news(result.agent_run_id).is_empty());
}

/// A lead that finished before its subagent did gets `NewsWaiting`, and a
/// continuation gets the report at its first turn boundary. The report
/// survives a checkpoint and resume while it waits.
#[tokio::test]
async fn news_for_an_idle_lead_waits_and_reaches_its_next_turn() {
    let server = serve(vec![
        (
            "lead",
            vec![start("Take your time."), complete("Started it.")],
        ),
        ("r1", vec![("gate", json!({})), complete("Took my time.")]),
    ])
    .await;
    let workspace = Workspace::new();
    let gate = Arc::new(Gate::default());
    let run_dir = workspace.0.join(".run");
    let workflow = builder(&server, &workspace, SubagentsConfig::default())
        .agent_tool("worker", gate.clone())
        .persistence(PersistenceConfig::new(&run_dir))
        .build()
        .unwrap();
    let mut events = workflow.subscribe_subagents();
    let lead = within(workflow.run_agent("lead", "Delegate."))
        .await
        .unwrap();
    assert_eq!(lead.summary, "Started it.");
    within(gate.started.notified()).await;
    gate.open.notify_one();
    let news = within(async {
        loop {
            let event = events.recv().await.unwrap();
            if let SubagentEventKind::NewsWaiting { mail_ids } = event.kind {
                assert_eq!(event.caller_run_id, lead.agent_run_id);
                return mail_ids;
            }
        }
    })
    .await;
    assert_eq!(news, [1]);
    let pending = workflow.pending_news(lead.agent_run_id);
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].kind, MailKind::Report);
    assert_eq!(pending[0].body, "Took my time.");

    // Saved, it waits across a resume.
    workflow.checkpoint().await.unwrap();
    drop(workflow);
    let latest = std::fs::read_to_string(run_dir.join("latest-checkpoint")).unwrap();
    let resumed = builder(&server, &workspace, SubagentsConfig::default())
        .agent_tool("worker", gate.clone())
        .persistence(PersistenceConfig::new(&run_dir))
        .resume_from(run_dir.join(latest.trim()))
        .build()
        .unwrap();
    assert_eq!(resumed.pending_news(lead.agent_run_id).len(), 1);
    assert_eq!(resumed.subagents()[0].state, SubagentState::Finished);
    let lead_result = resumed.agent_result(lead.agent_run_id).unwrap();
    let continued = within(resumed.continue_agent(&lead_result, "Your agents have news."))
        .await
        .unwrap();
    assert_eq!(continued.agent_run_id, lead.agent_run_id);
    let last = bodies_of(&server, "lead").pop().unwrap();
    assert!(last.contains("Your agents have news."));
    assert!(
        last.contains("[mail 1] r1 (agent `worker`) finished. Its report:\\n  Took my time."),
        "{last}"
    );
    assert!(resumed.pending_news(lead.agent_run_id).is_empty());
}

/// Messages go both ways while a subagent runs, and each wait returns the
/// text itself. The subagent asks, the lead answers, the subagent reports.
/// A message to the finished subagent continues its run, with its context.
#[tokio::test]
async fn messages_go_both_ways_and_a_finished_subagent_continues() {
    let server = serve(vec![
        (
            "lead",
            vec![
                start("Ask me first."),
                wait(),
                (
                    "message_agent",
                    json!({ "to": "r1", "message": "Use blue." }),
                ),
                wait(),
                (
                    "message_agent",
                    json!({ "to": "r1", "message": "Now make it red." }),
                ),
                wait(),
            ],
        ),
        (
            "r1",
            vec![
                (
                    "message_agent",
                    json!({ "to": "lead", "message": "Which colour?" }),
                ),
                wait(),
                complete("Painted it blue."),
                complete("Painted it red."),
            ],
        ),
    ])
    .await;
    let workspace = Workspace::new();
    let workflow = builder(&server, &workspace, SubagentsConfig::default())
        .build()
        .unwrap();
    within(workflow.run_agent("lead", "Paint.")).await.unwrap();
    let lead = bodies_of(&server, "lead");
    let asked = result_of(&lead[2], "lead", 1);
    assert!(
        asked.contains(
            "r1 (agent `worker`) sent you a message (it goes on working):\n\nWhich colour?"
        ),
        "{asked}"
    );
    assert!(result_of(&lead[4], "lead", 3).contains("Painted it blue."));
    let sent = result_of(&lead[5], "lead", 4);
    assert!(
        sent.contains("continues its task with your message"),
        "{sent}"
    );
    assert!(result_of(&lead[6], "lead", 5).contains("Painted it red."));

    let worker = bodies_of(&server, "r1");
    let answered = result_of(&worker[2], "r1", 1);
    assert!(
        answered.contains("Your lead sent you a message:\n\nUse blue."),
        "{answered}"
    );
    // Continued, the same conversation, with the message after the report.
    let continued = worker.last().unwrap();
    assert!(continued.contains("Painted it blue."));
    assert!(continued.contains("Now make it red."));
    let records = workflow.subagents();
    assert_eq!(records.len(), 1, "continued, not started again");
    assert_eq!(records[0].report.as_deref(), Some("Painted it red."));
}

/// The host's message goes as the lead's would, under the host's heading.
/// A finished subagent continues with it. The lead gets a copy with its
/// news, after the report before it and before the report it brings.
#[tokio::test]
async fn the_hosts_message_continues_a_subagent_and_its_lead_gets_a_copy() {
    let server = serve(vec![
        ("lead", vec![start("Paint it."), complete("Started it.")]),
        (
            "r1",
            vec![complete("Painted it blue."), complete("Painted it red.")],
        ),
    ])
    .await;
    let workspace = Workspace::new();
    let workflow = builder(&server, &workspace, SubagentsConfig::default())
        .build()
        .unwrap();
    let lead = within(workflow.run_agent("lead", "Delegate."))
        .await
        .unwrap();
    until(|| workflow.subagents()[0].state == SubagentState::Finished).await;
    let send = |to: &str| {
        workflow.message_subagent(
            to,
            "Now make it red.",
            "The user sent you a message:",
            "The user messaged r1 (a copy for you):",
        )
    };
    assert!(send("r9").is_err());
    let sent = send("r1").unwrap();
    assert!(sent.contains("continues its task"), "{sent}");
    until(|| workflow.subagents()[0].report.as_deref() == Some("Painted it red.")).await;
    let continued = bodies_of(&server, "r1").pop().unwrap();
    assert!(
        continued.contains("The user sent you a message:\\n  Now make it red."),
        "{continued}"
    );
    let news = workflow.pending_news(lead.agent_run_id);
    let kinds: Vec<(MailKind, &str)> = news
        .iter()
        .map(|item| (item.kind, item.heading.as_str()))
        .collect();
    assert_eq!(
        kinds,
        [
            (
                MailKind::Report,
                "r1 (agent `worker`) finished. Its report:"
            ),
            (MailKind::Copy, "The user messaged r1 (a copy for you):"),
            (
                MailKind::Report,
                "r1 (agent `worker`) finished. Its report:"
            ),
        ]
    );
}

/// Over the cap a start is queued, and starts when a place frees up.
#[tokio::test]
async fn starts_over_the_cap_wait_in_a_queue() {
    let server = serve(vec![
        (
            "lead",
            vec![
                start("First."),
                start("Second."),
                ("list_agents", json!({})),
                ("wait_for_agents", json!({ "all": true })),
            ],
        ),
        ("r1", vec![complete("One.")]),
        ("r2", vec![complete("Two.")]),
    ])
    .await;
    let workspace = Workspace::new();
    let workflow = builder(
        &server,
        &workspace,
        SubagentsConfig::default().max_running(1),
    )
    .build()
    .unwrap();
    let mut events = workflow.subscribe_subagents();
    within(workflow.run_agent("lead", "Delegate twice."))
        .await
        .unwrap();
    let lead = bodies_of(&server, "lead");
    let queued = result_of(&lead[2], "lead", 1);
    assert!(queued.starts_with("Queued r2 (agent `worker`)"), "{queued}");
    // Each report reaches the lead once, at a turn boundary, or in the wait.
    let all = result_of(&lead[4], "lead", 3);
    assert!(all.contains("Two."), "{all}");
    assert!(lead[4].contains("One."));
    assert!(all.contains("None of your agent runs is running now."));
    let mut order = Vec::new();
    while let Ok(event) = events.try_recv() {
        match event.kind {
            SubagentEventKind::Queued
            | SubagentEventKind::Started
            | SubagentEventKind::Finished { .. } => {
                order.push(format!(
                    "{} {:?}",
                    event.handle,
                    std::mem::discriminant(&event.kind)
                ));
            }
            _ => {}
        }
    }
    let position = |handle: &str, kind: SubagentEventKind| {
        order
            .iter()
            .position(|line| *line == format!("{handle} {:?}", std::mem::discriminant(&kind)))
            .unwrap()
    };
    assert!(
        position("r2", SubagentEventKind::Queued)
            < position(
                "r1",
                SubagentEventKind::Finished {
                    summary: String::new()
                }
            )
    );
    assert!(
        position(
            "r1",
            SubagentEventKind::Finished {
                summary: String::new()
            }
        ) < position("r2", SubagentEventKind::Started)
    );
    assert!(
        workflow
            .subagents()
            .iter()
            .all(|run| run.state == SubagentState::Finished)
    );
}

/// A queued start the lead stops never runs, and the lead's message starts
/// it later, from its task, with the message.
#[tokio::test]
async fn a_queued_start_stopped_starts_with_a_later_message() {
    let server = serve(vec![
        (
            "lead",
            vec![
                start("First."),
                start("Second."),
                ("stop_agent", json!({ "run": "r2" })),
                (
                    "message_agent",
                    json!({ "to": "r2", "message": "Do it after all." }),
                ),
                ("message_agent", json!({ "to": "r1", "message": "Finish." })),
                ("wait_for_agents", json!({ "all": true })),
            ],
        ),
        ("r1", vec![wait(), complete("One.")]),
        ("r2", vec![complete("Two.")]),
    ])
    .await;
    let workspace = Workspace::new();
    let workflow = builder(
        &server,
        &workspace,
        SubagentsConfig::default().max_running(1),
    )
    .build()
    .unwrap();
    within(workflow.run_agent("lead", "Delegate twice."))
        .await
        .unwrap();
    let lead = bodies_of(&server, "lead");
    let stopped = result_of(&lead[3], "lead", 2);
    assert!(
        stopped.contains("Stopped r2 before it started"),
        "{stopped}"
    );
    let all = result_of(&lead[6], "lead", 5);
    assert!(lead[6].contains("One.") && all.contains("Two."), "{all}");
    let second = bodies_of(&server, "r2");
    assert!(second[0].contains("Second."));
    assert!(
        second.iter().any(|body| body.contains("Do it after all.")),
        "the lead's message reaches it"
    );
    assert!(
        workflow
            .subagents()
            .iter()
            .all(|run| run.state == SubagentState::Finished)
    );
}

/// A lead's stop winds its subagent down. The subagent saves its progress
/// and reports, and the lead is told which run stopped and why. A message
/// restarts it where it stopped.
#[tokio::test]
async fn a_stopped_subagent_reports_and_restarts_with_a_message() {
    let server = ResponsesServer::start(|_, body| {
        let role = role(body);
        let turn = turn(body);
        let id = format!("{role}_{turn}");
        Some(match (role.as_str(), turn) {
            ("lead", 0) => tool_call_turn(
                &id,
                "start_agent",
                json!({ "agent": "worker", "task": "Work long." }),
            ),
            ("lead", 1) => tool_call_turn(
                &id,
                "stop_agent",
                json!({ "run": "r1", "reason": "plans changed" }),
            ),
            ("lead", 2) => tool_call_turn(&id, "wait_for_agents", json!({})),
            ("lead", 3) => tool_call_turn(
                &id,
                "message_agent",
                json!({ "to": "r1", "message": "Carry on after all." }),
            ),
            ("lead", 4) => tool_call_turn(&id, "wait_for_agents", json!({})),
            ("r1", _) if body.contains("Carry on after all.") => tool_call_turn(
                &id,
                "complete_task",
                json!({ "summary": "Finished after all." }),
            ),
            ("r1", _) if body.contains("Your run is being stopped") => {
                tool_call_turn(&id, "complete_task", json!({ "summary": "Half done." }))
            }
            ("r1", _) => tool_call_turn(&id, "gate", json!({})),
            (_, _) => tool_call_turn(&id, "complete_task", json!({ "summary": "lead done" })),
        })
    })
    .await;
    let workspace = Workspace::new();
    let gate = Arc::new(Gate::default());
    let workflow = builder(&server, &workspace, SubagentsConfig::default())
        .agent_tool("worker", gate.clone())
        .build()
        .unwrap();
    within(workflow.run_agent("lead", "Delegate."))
        .await
        .unwrap();
    let lead = bodies_of(&server, "lead");
    let stopping = result_of(&lead[2], "lead", 1);
    assert!(stopping.starts_with("r1 is stopping"), "{stopping}");
    let told = result_of(&lead[3], "lead", 2);
    assert!(
        told.contains(
            "r1 (agent `worker`) stopped before it finished: you stopped it: plans changed."
        ) && told.contains("Half done."),
        "{told}"
    );
    let restarted = result_of(&lead[4], "lead", 3);
    assert!(
        restarted.contains("restarts where it stopped"),
        "{restarted}"
    );
    assert!(result_of(&lead[5], "lead", 4).contains("Finished after all."));
    let record = &workflow.subagents()[0];
    assert_eq!(record.state, SubagentState::Finished);
}

/// A run stopped by the host tells its lead too.
#[tokio::test]
async fn a_host_stop_is_reported_to_the_lead() {
    let server = serve(vec![
        ("lead", vec![start("Work."), wait()]),
        ("r1", vec![("gate", json!({}))]),
    ])
    .await;
    let workspace = Workspace::new();
    let gate = Arc::new(Gate::default());
    let workflow = Arc::new(
        builder(&server, &workspace, SubagentsConfig::default())
            .agent_tool("worker", gate.clone())
            .build()
            .unwrap(),
    );
    let run = tokio::spawn({
        let workflow = workflow.clone();
        async move { workflow.run_agent("lead", "Delegate.").await }
    });
    within(gate.started.notified()).await;
    let id = workflow.subagents()[0].run_id;
    assert!(workflow.stop_subagent(id, crate::StopRequest::operator("maintenance")));
    within(run).await.unwrap().unwrap();
    let lead = bodies_of(&server, "lead");
    let told = result_of(&lead[2], "lead", 1);
    assert!(
        told.contains("the workflow's host stopped it (maintenance)"),
        "{told}"
    );
    assert_eq!(workflow.subagents()[0].state, SubagentState::Stopped);
}

/// A hook whose line for each run says how it ended and whether it was
/// given the run's result.
pub(super) struct Noting;

impl SubagentHook for Noting {
    fn prepare(&self, _: &StartRequest, _: &mut AgentConfig) -> Result<(), String> {
        Ok(())
    }

    fn report_note(&self, record: &SubagentRecord, result: Option<&AgentResult>) -> Option<String> {
        let given = result.map_or("no result", |_| "its result");
        Some(format!(
            "{} used 12 tokens ({:?}, {given}).\n",
            record.handle, record.state
        ))
    }
}

/// The host's line ends the news that a run finished and the news that the
/// host stopped it, whose lead reads it with the rest.
#[tokio::test]
async fn the_hosts_line_ends_the_news_of_a_run_that_finished_or_stopped() {
    let server = serve(vec![
        (
            "lead",
            vec![start("Count."), start("Work."), wait(), wait()],
        ),
        ("r1", vec![complete("There are 3 files.")]),
        ("r2", vec![("gate", json!({}))]),
    ])
    .await;
    let workspace = Workspace::new();
    let gate = Arc::new(Gate::default());
    let workflow = Arc::new(
        builder(
            &server,
            &workspace,
            SubagentsConfig::default().hook(Arc::new(Noting)),
        )
        .agent_tool("worker", gate.clone())
        .build()
        .unwrap(),
    );
    let run = tokio::spawn({
        let workflow = workflow.clone();
        async move { workflow.run_agent("lead", "Delegate.").await }
    });
    within(gate.started.notified()).await;
    let id = workflow.subagents()[1].run_id;
    assert!(workflow.stop_subagent(id, crate::StopRequest::operator("maintenance")));
    within(run).await.unwrap().unwrap();
    let lead = bodies_of(&server, "lead");
    let news = [
        result_of(&lead[3], "lead", 2),
        result_of(&lead[4], "lead", 3),
    ]
    .join("\n");
    assert!(
        news.contains(
            "finished. Its report:\n\nThere are 3 files.\n\nr1 used 12 tokens (Finished, its result)."
        ),
        "{news}"
    );
    assert!(
        news.contains(
            "message_agent restarts it where it stopped.\n\nr2 used 12 tokens (Stopped, its result)."
        ),
        "{news}"
    );
}

/// A hook whose `report_note` panics adds no line, and the lead still gets
/// the report.
#[tokio::test]
async fn a_report_note_that_panics_leaves_the_news_alone() {
    struct Panicking;
    impl SubagentHook for Panicking {
        fn prepare(&self, _: &StartRequest, _: &mut AgentConfig) -> Result<(), String> {
            Ok(())
        }

        fn report_note(&self, _: &SubagentRecord, _: Option<&AgentResult>) -> Option<String> {
            panic!("a bug in the host's note");
        }
    }
    let server = serve(vec![
        ("lead", vec![start("Count."), wait()]),
        ("r1", vec![complete("There are 3 files.")]),
    ])
    .await;
    let workspace = Workspace::new();
    let workflow = builder(
        &server,
        &workspace,
        SubagentsConfig::default().hook(Arc::new(Panicking)),
    )
    .build()
    .unwrap();
    within(workflow.run_agent("lead", "Delegate."))
        .await
        .unwrap();
    let waited = result_of(&bodies_of(&server, "lead")[2], "lead", 1);
    assert!(
        waited.contains("[mail 1] r1 (agent `worker`) finished. Its report:\n\nThere are 3 files."),
        "{waited}"
    );
    assert!(!waited.contains("a bug in the host's note"), "{waited}");
}

async fn start_worker(workflow: &Workflow, caller: Uuid, task: &str) -> Uuid {
    let ctx = workflow.context();
    ctx.subagents
        .start(
            ctx,
            caller,
            "lead",
            0,
            &ctx.workspace,
            "worker",
            task,
            None,
            false,
            None,
            None,
            Default::default(),
        )
        .await
        .unwrap();
    workflow.subagents().last().unwrap().run_id
}

#[tokio::test]
async fn model_errors_a_lead_can_resume() {
    use crate::policy::AgentPause;
    use crate::test_support::{Reply, text_turn};
    use arko_agents::{ErrorRecoveryCause, LLMErrorPolicy};
    use arko_ai::ErrorKind;

    let cases = [
        (401, "invalid_api_key", ErrorKind::Authentication),
        (403, "permission_denied", ErrorKind::Permission),
        (404, "model_not_found", ErrorKind::NotFound),
        (400, "context_length_exceeded", ErrorKind::ContextOverflow),
        (413, "request_too_large", ErrorKind::RequestTooLarge),
        (400, "cyber_policy", ErrorKind::CyberPolicy),
        (200, "unusable", ErrorKind::Unknown),
        (400, "content_policy_violation", ErrorKind::Refusal),
    ];
    for (status, code, kind) in cases {
        let server = ResponsesServer::start_async(move |n, _| {
            let reply = match (n, status) {
                (0, 200) => Reply::Stream(text_turn("m1", "No tool call.")),
                (0, _) => Reply::Status {
                    status,
                    retry_after: None,
                    body: json!({"error": {"code": code, "message": "The request was rejected."}})
                        .to_string(),
                },
                _ => Reply::Stream(complete_turn("m2", "Counted.")),
            };
            Box::pin(async move { Some(reply) })
        })
        .await;
        let workspace = Workspace::new();
        let mut worker = agent_config("Worker");
        worker.llm_error_policy =
            LLMErrorPolicy::RetryThenPauseAndAwaitApproval { max_attempts: 1 };
        let workflow = builder_with(&server, &workspace, SubagentsConfig::default(), worker)
            .build()
            .unwrap();
        let ctx = workflow.context();
        let lead = Uuid::new_v4();
        let id = start_worker(&workflow, lead, "Count the files.").await;
        let expected = if kind == ErrorKind::Refusal {
            SubagentState::Failed
        } else {
            SubagentState::Stopped
        };
        until(|| !workflow.subagents()[0].state.is_active()).await;
        assert_eq!(workflow.subagents()[0].state, expected, "{code}");
        let run = workflow.agent_result(id).unwrap();
        let mail = ctx.subagents.pending(lead);
        assert_eq!(server.bodies().len(), 1, "{code}");
        if code == "content_policy_violation" {
            assert_eq!(run.status, AgentRunStatus::Failed, "{code}");
            assert_eq!(run.failure_cause(), Some(&ErrorRecoveryCause::Refusal));
            assert!(mail[0].heading.contains("refused the task"), "{mail:?}");
            assert!(ctx.subagents.message(ctx, lead, "r1", "Continue.").is_err());
            continue;
        }
        let pause = AgentPause::of(&run.task().unwrap().current_state);
        assert_eq!(
            run.status,
            AgentRunStatus::Paused,
            "{code}: {:?}",
            run.error
        );
        let Some(AgentPause::ErrorRecovery {
            error,
            cause,
            error_kind,
        }) = pause
        else {
            panic!("{code}: {pause:?}");
        };
        assert_eq!(
            cause,
            if status == 200 {
                ErrorRecoveryCause::UnusableResponses
            } else {
                ErrorRecoveryCause::NonRetryable
            },
            "{code}"
        );
        assert_eq!(
            error_kind,
            (kind != ErrorKind::Unknown).then_some(kind),
            "{code}"
        );
        assert!(mail[0].body.contains(&error), "{mail:?}");
        assert!(
            mail[0].body.contains("message_agent continues it"),
            "{mail:?}"
        );
        ctx.subagents.message(ctx, lead, "r1", "Continue.").unwrap();
        until(|| workflow.subagents()[0].state == SubagentState::Finished).await;
        assert_eq!(workflow.agent_result(id).unwrap().summary, "Counted.");
        let bodies = server.bodies();
        assert_eq!(bodies.len(), 2, "{code}");
        assert!(
            bodies[1].contains("Count the files.") && bodies[1].contains("Continue."),
            "{code}"
        );
    }
}

#[tokio::test]
async fn a_worker_paused_at_a_saved_error_waits_for_a_message_after_reopen() {
    let (server, workspace, path, lead, id) = saved_worker_error(
        401,
        "invalid_api_key",
        "Credential expired.",
        AgentRunStatus::Paused,
    )
    .await;
    let reopened = builder(&server, &workspace, SubagentsConfig::default())
        .persistence(PersistenceConfig::new(workspace.0.join(".run")))
        .resume_from(path)
        .build()
        .unwrap();
    assert!(reopened.resume_subagents().is_empty());
    assert_eq!(bodies_of(&server, "r1").len(), 1);
    let news = reopened.pending_news(lead);
    assert!(
        news.iter()
            .any(|item| item.body.contains("Credential expired.")
                && item.body.contains("message_agent continues it")),
        "{news:?}"
    );
    reopened
        .context()
        .subagents
        .message(reopened.context(), lead, "r1", "Continue counting.")
        .unwrap();
    until(|| reopened.subagents()[0].state == SubagentState::Finished).await;
    assert_eq!(reopened.agent_result(id).unwrap().summary, "Counted.");
    assert_eq!(bodies_of(&server, "r1").len(), 2);
}

#[tokio::test]
async fn a_saved_content_refusal_is_reported_to_the_lead_after_reopen() {
    let (server, workspace, path, lead, _) = saved_worker_error(
        400,
        "content_policy_violation",
        "This content was refused.",
        AgentRunStatus::Failed,
    )
    .await;
    let reopened = builder(&server, &workspace, SubagentsConfig::default())
        .persistence(PersistenceConfig::new(workspace.0.join(".run")))
        .resume_from(path)
        .build()
        .unwrap();
    assert!(reopened.resume_subagents().is_empty());
    let news = reopened.pending_news(lead);
    assert!(
        news.iter()
            .any(|item| item.heading.contains("refused the task")
                && item.body.contains("This content was refused.")),
        "{news:?}"
    );
    assert!(
        reopened
            .context()
            .subagents
            .message(reopened.context(), lead, "r1", "Continue counting.")
            .is_err()
    );
    assert_eq!(bodies_of(&server, "r1").len(), 1);
}

/// A checkpoint with the task saved but the board still running the worker.
async fn saved_worker_error(
    status: u16,
    code: &'static str,
    message: &'static str,
    outcome: AgentRunStatus,
) -> (ResponsesServer, Workspace, std::path::PathBuf, Uuid, Uuid) {
    use crate::persistence::state::WorkflowState;
    use crate::test_support::Reply;
    let finish = Arc::new(tokio::sync::Notify::new());
    let finish_worker = finish.clone();
    let server = ResponsesServer::start_async(move |_, body| {
        let finish = finish_worker.clone();
        Box::pin(async move {
            let reply = match (role(&body).as_str(), turn(&body)) {
                ("lead", 0) => Reply::Stream(tool_call_turn(
                    "start",
                    "start_agent",
                    json!({"agent": "worker", "task": "Count the files."}),
                )),
                ("lead", _) => Reply::Stream(complete_turn("lead_done", "Delegated.")),
                _ if body.contains("Continue counting.") => {
                    Reply::Stream(complete_turn("worker_done", "Counted."))
                }
                _ => {
                    finish.notified().await;
                    Reply::Status {
                        status,
                        retry_after: None,
                        body: json!({"error": {"code": code, "message": message}}).to_string(),
                    }
                }
            };
            Some(reply)
        })
    })
    .await;
    let workspace = Workspace::new();
    let dir = workspace.0.join(".run");
    let build = || {
        builder(&server, &workspace, SubagentsConfig::default())
            .persistence(PersistenceConfig::new(&dir))
    };
    let workflow = build().build().unwrap();
    let lead = within(workflow.run_agent("lead", "Delegate."))
        .await
        .unwrap();
    finish.notify_one();
    until(|| {
        workflow
            .subagents()
            .first()
            .is_some_and(|worker| !worker.state.is_active())
    })
    .await;
    let id = workflow.subagents()[0].run_id;
    // The task's pause is saved before the board posts the worker's news.
    let path = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("checkpoint-") && name.ends_with(".json"))
        })
        .find(|path| {
            let state: WorkflowState =
                serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
            state.subagents.is_some_and(|board| {
                board
                    .runs
                    .iter()
                    .any(|run| run.run_id == id && run.state == SubagentState::Running)
            }) && state
                .agent_runs
                .iter()
                .any(|run| run.agent_run_id == id && run.status == outcome)
        })
        .expect("checkpoint with the task saved before the board settled");
    (server, workspace, path, lead.agent_run_id, id)
}

#[tokio::test]
async fn a_host_stop_of_a_queued_subagent_saves_news_and_allows_restart() {
    let server = serve(vec![("r1", vec![("gate", json!({}))])]).await;
    let workspace = Workspace::new();
    let run_dir = workspace.0.join(".run");
    let gate = Arc::new(Gate::default());
    let workflow = builder(
        &server,
        &workspace,
        SubagentsConfig::default().max_running(1),
    )
    .agent_tool("worker", gate.clone())
    .persistence(PersistenceConfig::new(&run_dir))
    .build()
    .unwrap();
    let caller = Uuid::new_v4();
    start_worker(&workflow, caller, "First.").await;
    let queued = start_worker(&workflow, caller, "Second.").await;
    within(gate.started.notified()).await;
    assert_eq!(workflow.subagents()[1].state, SubagentState::Queued);
    assert!(workflow.stop_subagent(queued, crate::StopRequest::operator("plans changed")));
    assert!(!workflow.stop_subagent(queued, crate::StopRequest::operator("again")));
    assert!(!workflow.stop_subagent(Uuid::new_v4(), crate::StopRequest::operator("unknown")));
    assert!(
        workflow.pending_news(caller).iter().any(|item| {
            item.kind == MailKind::Stopped && item.heading.contains("plans changed")
        })
    );
    workflow.checkpoint().await.unwrap();
    let latest = std::fs::read_to_string(run_dir.join("latest-checkpoint")).unwrap();
    let saved =
        crate::persistence::PersistenceManager::load_checkpoint(&run_dir.join(latest.trim()))
            .await
            .unwrap()
            .subagents
            .unwrap();
    assert_eq!(saved.runs[1].state, SubagentState::Stopped);
    assert_eq!(saved.runs[1].pending, None);
    assert!(saved.mail.iter().any(|item| item.kind == MailKind::Stopped));
    gate.open.notify_one();
    until(|| workflow.active_subagents().is_empty()).await;
    assert!(bodies_of(&server, "r2").is_empty());
    workflow
        .context()
        .subagents
        .message(workflow.context(), caller, "r2", "Do it after all.")
        .unwrap();
    until(|| workflow.subagents()[1].state == SubagentState::Finished).await;
    assert!(bodies_of(&server, "r2")[0].contains("Second."));
    assert!(
        bodies_of(&server, "r2")
            .iter()
            .any(|body| body.contains("Do it after all."))
    );
}

#[tokio::test]
async fn a_host_stop_before_registration_is_applied_and_allows_restart() {
    for (wraps_up, escalate) in [(false, false), (true, false), (true, true)] {
        let server = serve(vec![]).await;
        let workspace = Workspace::new();
        let workflow = builder(&server, &workspace, SubagentsConfig::default())
            .build()
            .unwrap();
        let caller = Uuid::new_v4();
        // The current-thread runtime cannot poll the spawned driver before
        // this task yields, so this stop precedes RunControl registration.
        let id = start_worker(&workflow, caller, "Work.").await;
        assert!(workflow.context().run_control.run_cancel(id).is_none());
        let mut request = crate::StopRequest::operator("startup stop");
        if wraps_up {
            request = request.wrap_up(Duration::from_secs(30));
        }
        assert!(workflow.stop_subagent(id, request.clone()));
        assert!(!workflow.stop_subagent(id, request));
        if escalate {
            assert!(workflow.stop_subagent(id, crate::StopRequest::operator("stop now")));
        }
        // A checkpoint in this same registration window preserves the
        // stop even though the agent has no saved Task yet.
        let saved =
            serde_json::to_string(&workflow.context().subagents.snapshot().unwrap()).unwrap();
        let restored = super::board::Board::new(
            Some(SubagentsConfig::default()),
            Some(serde_json::from_str(&saved).unwrap()),
            &[],
            Uuid::new_v4(),
            None,
        );
        assert_eq!(restored.records()[0].state, SubagentState::Stopped);
        assert_eq!(restored.records()[0].error.as_deref(), Some("startup stop"));
        assert!(
            restored
                .pending(caller)
                .iter()
                .any(|item| item.kind == MailKind::Stopped)
        );
        until(|| workflow.subagents()[0].state == SubagentState::Stopped).await;
        let stopped = workflow.agent_result(id).unwrap().stopped_by.unwrap();
        assert_eq!(stopped.reason, "startup stop");
        assert_eq!(stopped.intent, Some(crate::RunStopIntent::Relaunch));
        if !wraps_up || escalate {
            assert!(bodies_of(&server, "r1").is_empty());
        }
        workflow
            .context()
            .subagents
            .message(workflow.context(), caller, "r1", "Carry on.")
            .unwrap();
        until(|| workflow.subagents()[0].state == SubagentState::Finished).await;
    }
}

/// A subagent's question goes to its lead, and the lead's message answers
/// it. The subagent gets the answer as its question's.
#[tokio::test]
async fn a_subagents_question_goes_to_its_lead() {
    let server = serve(vec![
        (
            "lead",
            vec![
                start("Ask before you act."),
                wait(),
                (
                    "message_agent",
                    json!({ "to": "r1", "message": "Yes, go ahead." }),
                ),
                wait(),
            ],
        ),
        (
            "r1",
            vec![
                (
                    "ask_user",
                    json!({ "questions": "May I delete the cache?" }),
                ),
                complete("Deleted it."),
            ],
        ),
    ])
    .await;
    let workspace = Workspace::new();
    let mut worker = agent_config("Worker");
    worker
        .tool_config
        .available_tool_names
        .push("ask_user".to_string());
    let workflow = builder_with(&server, &workspace, SubagentsConfig::default(), worker)
        .build()
        .unwrap();
    within(workflow.run_agent("lead", "Delegate."))
        .await
        .unwrap();
    let lead = bodies_of(&server, "lead");
    let asked = result_of(&lead[2], "lead", 1);
    assert!(
        asked.contains("r1 (agent `worker`) asks you") && asked.contains("May I delete the cache?"),
        "{asked}"
    );
    assert!(
        result_of(&lead[3], "lead", 2).contains("gets it as the answer"),
        "{}",
        result_of(&lead[3], "lead", 2)
    );
    assert!(
        result_of(&lead[4], "lead", 3).contains("Deleted it."),
        "{}",
        result_of(&lead[4], "lead", 3)
    );
    let worker = bodies_of(&server, "r1");
    assert!(worker.last().unwrap().contains("Yes, go ahead."));
}

/// A subagent's question goes to its lead as text with its id, choices, and
/// default, and the subagent waits for the answer, even when its
/// configuration lets questions be answered later and it passes
/// `wait: false`.
#[tokio::test]
async fn a_subagents_question_reaches_its_lead_with_its_structure() {
    let server = serve(vec![
        (
            "lead",
            vec![
                start("Ask before you act."),
                wait(),
                ("message_agent", json!({ "to": "r1", "message": "q1 Yes" })),
                wait(),
            ],
        ),
        (
            "r1",
            vec![
                (
                    "ask_user",
                    json!({ "questions": [{
                        "question": "May I delete the cache?",
                        "choices": ["Yes", "No"],
                        "default": "No"
                    }], "wait": false }),
                ),
                complete("Deleted it."),
            ],
        ),
    ])
    .await;
    let workspace = Workspace::new();
    let mut worker = agent_config("Worker");
    worker
        .tool_config
        .available_tool_names
        .push("ask_user".to_string());
    worker.tool_config.async_questions = true;
    let workflow = builder_with(&server, &workspace, SubagentsConfig::default(), worker)
        .build()
        .unwrap();
    within(workflow.run_agent("lead", "Delegate."))
        .await
        .unwrap();
    let lead = bodies_of(&server, "lead");
    let asked = result_of(&lead[2], "lead", 1);
    assert!(
        asked.contains("q1 May I delete the cache?\n   Choices: Yes | No\n   Default: No"),
        "{asked}"
    );
    let worker = bodies_of(&server, "r1");
    assert!(!worker[1].contains("Asked q1"), "{}", worker[1]);
    assert!(worker.last().unwrap().contains("q1 Yes"));
}

/// Linked subagents message each other, up to the cap between two of
/// their lead's messages, and the lead may get a copy.
#[tokio::test]
async fn linked_subagents_message_each_other_up_to_a_cap() {
    let server = serve(vec![
        (
            "lead",
            vec![
                (
                    "start_agent",
                    json!({ "agent": "worker", "task": "Wait for r2." }),
                ),
                (
                    "start_agent",
                    json!({ "agent": "worker", "task": "Tell r1.", "peers": "r1" }),
                ),
                ("wait_for_agents", json!({ "all": true })),
            ],
        ),
        ("r1", vec![wait()]),
        (
            "r2",
            vec![
                (
                    "message_agent",
                    json!({ "to": "r1", "message": "Found it." }),
                ),
                ("message_agent", json!({ "to": "r1", "message": "Again." })),
            ],
        ),
    ])
    .await;
    let workspace = Workspace::new();
    let workflow = builder(
        &server,
        &workspace,
        SubagentsConfig::default()
            .max_peer_messages(1)
            .copy_peer_messages_to_lead(true),
    )
    .build()
    .unwrap();
    within(workflow.run_agent("lead", "Delegate."))
        .await
        .unwrap();
    let r1 = bodies_of(&server, "r1");
    let got = result_of(&r1[1], "r1", 0);
    assert!(
        got.contains(
            "r2 (agent `worker`), another agent run of your lead, sent you a message:\n\nFound it."
        ),
        "{got}"
    );
    let r2 = bodies_of(&server, "r2");
    let refused = result_of(&r2[2], "r2", 1);
    assert!(refused.contains("the most allowed"), "{refused}");
    let lead = bodies_of(&server, "lead");
    let all = lead.iter().map(|body| body.as_str()).collect::<String>();
    assert!(all.contains("sent r1 a message (a copy for you)"));
    // Unlinked, r1 can't message r2's peers it doesn't know, and r2 linked them both ways.
    assert_eq!(
        workflow.subagents()[1].peers,
        vec![workflow.subagents()[0].run_id]
    );
}

/// Runs started in one group message each other, whichever started first,
/// and a run outside it can't. The one that starts later is told the ids of
/// those already in it, and its lead which they are.
#[tokio::test]
async fn runs_of_a_group_message_each_other() {
    let server = serve(vec![
        (
            "lead",
            vec![
                (
                    "start_agent",
                    json!({ "agent": "worker", "task": "Wait for r2.", "group": "team" }),
                ),
                (
                    "start_agent",
                    json!({ "agent": "worker", "task": "Tell r1.", "group": "team" }),
                ),
                (
                    "start_agent",
                    json!({ "agent": "worker", "task": "Tell r1 too.", "peers": "r9" }),
                ),
                (
                    "start_agent",
                    json!({ "agent": "worker", "task": "Tell r1 too." }),
                ),
                ("wait_for_agents", json!({ "all": true })),
            ],
        ),
        ("r1", vec![wait()]),
        (
            "r2",
            vec![(
                "message_agent",
                json!({ "to": "r1", "message": "Found it." }),
            )],
        ),
        (
            "r3",
            vec![("message_agent", json!({ "to": "r1", "message": "Me too." }))],
        ),
    ])
    .await;
    let workspace = Workspace::new();
    let workflow = builder(&server, &workspace, SubagentsConfig::default())
        .build()
        .unwrap();
    within(workflow.run_agent("lead", "Delegate."))
        .await
        .unwrap();
    let lead = bodies_of(&server, "lead");
    let first = result_of(&lead[1], "lead", 0);
    assert!(first.contains("It's the first in group `team`."), "{first}");
    let second = result_of(&lead[2], "lead", 1);
    assert!(
        second.contains("It's in group `team` with r1, and they may message each other."),
        "{second}"
    );
    let unknown = result_of(&lead[3], "lead", 2);
    assert!(
        unknown.contains("r9 is not one of your agent runs (yet)")
            && unknown.contains("link_agents"),
        "{unknown}"
    );
    let r1 = bodies_of(&server, "r1");
    let got = r1.iter().map(|body| body.as_str()).collect::<String>();
    assert!(got.contains("Found it."), "{got}");
    assert!(
        got.contains("r2 (agent `worker`) joined your group `team`."),
        "{got}"
    );
    assert!(!got.contains("Me too."), "{got}");
    assert!(bodies_of(&server, "r2")[0].contains("You may also message r1."));
    let r3 = bodies_of(&server, "r3");
    assert!(
        result_of(&r3[1], "r3", 0).contains("hasn't linked you with r1"),
        "{}",
        result_of(&r3[1], "r3", 0)
    );
    let runs = workflow.subagents();
    assert_eq!(runs[0].peers, vec![runs[1].run_id]);
    assert_eq!(runs[1].peers, vec![runs[0].run_id]);
    assert_eq!(runs[0].group.as_deref(), Some("team"));
    assert!(runs[2].peers.is_empty());
}

/// A run works in the directory it is given, namely the host's
/// `run_agent_with`, and `start_agent`'s `workspace` (inside the caller's
/// directory only).
#[tokio::test]
async fn runs_work_in_their_own_directories() {
    let workspace = Workspace::new();
    std::fs::create_dir_all(workspace.0.join("a/b")).unwrap();
    let server = serve(vec![
        (
            "lead",
            vec![
                ("where", json!({})),
                (
                    "start_agent",
                    json!({ "agent": "worker", "task": "Where are you?", "workspace": "b" }),
                ),
                (
                    "start_agent",
                    json!({ "agent": "worker", "task": "Escape.", "workspace": "../.." }),
                ),
                wait(),
            ],
        ),
        ("r1", vec![("where", json!({}))]),
    ])
    .await;
    let workflow = builder(&server, &workspace, SubagentsConfig::default())
        .global_tool(Arc::new(Where))
        .build()
        .unwrap();
    let result =
        within(workflow.run_agent_with("lead", "Look.", crate::RunOptions::new().workspace("a")))
            .await
            .unwrap();
    let a = workspace.0.join("a");
    assert_eq!(result.task().unwrap().current_working_directory, a);
    let lead = bodies_of(&server, "lead");
    assert_eq!(
        result_of(&lead[1], "lead", 0),
        format!("here: {}", a.display())
    );
    let escaped = result_of(&lead[3], "lead", 2);
    assert!(
        escaped.contains("must be inside your working directory"),
        "{escaped}"
    );
    let worker = bodies_of(&server, "r1");
    assert_eq!(
        result_of(&worker[1], "r1", 0),
        format!("here: {}", a.join("b").display())
    );
    assert_eq!(workflow.subagents()[0].workspace, a.join("b"));
    // A directory that doesn't exist is refused.
    let error = workflow
        .run_agent_with(
            "lead",
            "Look.",
            crate::RunOptions::new().workspace("missing"),
        )
        .await
        .unwrap_err();
    assert!(error.to_string().contains("does not exist"), "{error}");
}

/// `start_agent`'s `workspace` is judged as the agents' path check judges a
/// path. A link inside the caller's directory that leads outside it is
/// refused, and one that stays inside is taken.
#[cfg(unix)]
#[tokio::test]
async fn a_workspace_through_a_link_out_of_the_callers_directory_is_refused() {
    let workspace = Workspace::new();
    std::fs::create_dir_all(workspace.0.join("a/b")).unwrap();
    std::fs::create_dir_all(workspace.0.join("outside")).unwrap();
    std::os::unix::fs::symlink("../outside", workspace.0.join("a/out")).unwrap();
    std::os::unix::fs::symlink("b", workspace.0.join("a/in")).unwrap();
    let server = serve(vec![
        (
            "lead",
            vec![
                (
                    "start_agent",
                    json!({ "agent": "worker", "task": "Escape.", "workspace": "out" }),
                ),
                (
                    "start_agent",
                    json!({ "agent": "worker", "task": "Escape.", "workspace": "out/" }),
                ),
                (
                    "start_agent",
                    json!({ "agent": "worker", "task": "Where are you?", "workspace": "in" }),
                ),
                wait(),
            ],
        ),
        ("r1", vec![("where", json!({}))]),
    ])
    .await;
    let workflow = builder(&server, &workspace, SubagentsConfig::default())
        .global_tool(Arc::new(Where))
        .build()
        .unwrap();
    within(workflow.run_agent_with("lead", "Look.", crate::RunOptions::new().workspace("a")))
        .await
        .unwrap();
    let lead = bodies_of(&server, "lead");
    for (body, call) in [(1, 0), (2, 1)] {
        let refused = result_of(&lead[body], "lead", call);
        assert!(
            refused.contains("must be inside your working directory")
                && refused.contains("symbolic link outside"),
            "{refused}"
        );
    }
    let runs = workflow.subagents();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].workspace, workspace.0.join("a/in"));
}

/// A start that is refused, by the host's hook or for its workspace, doesn't
/// use up a handle. The next one gets the handle the refused one would have had.
#[tokio::test]
async fn a_refused_start_does_not_use_up_a_handle() {
    let workspace = Workspace::new();
    let server = serve(vec![(
        "lead",
        vec![
            start("Refuse this."),
            (
                "start_agent",
                json!({ "agent": "worker", "task": "Escape.", "workspace": "../.." }),
            ),
            start("Count the files."),
            wait(),
        ],
    )])
    .await;
    let config = SubagentsConfig::default().hook(Arc::new(
        |request: &StartRequest, _config: &mut AgentConfig| {
            if request.task.contains("Refuse") {
                Err("not today".to_string())
            } else {
                Ok(())
            }
        },
    ));
    let workflow = builder(&server, &workspace, config).build().unwrap();
    within(workflow.run_agent("lead", "Delegate."))
        .await
        .unwrap();
    let lead = bodies_of(&server, "lead");
    assert!(result_of(&lead[1], "lead", 0).contains("not today"));
    assert!(result_of(&lead[2], "lead", 1).contains("must be inside your working directory"));
    let started = result_of(&lead[3], "lead", 2);
    assert!(
        started.starts_with("Started r1 (agent `worker`)."),
        "{started}"
    );
    let handles: Vec<_> = workflow
        .subagents()
        .into_iter()
        .map(|run| run.handle)
        .collect();
    assert_eq!(handles, ["r1"]);
}

/// A provider that makes a directory per run and counts removals.
#[derive(Debug, Default)]
struct Folders {
    root: std::path::PathBuf,
    removed: AtomicUsize,
}

#[async_trait::async_trait]
impl WorkspaceProvider for Folders {
    async fn create(&self, request: &WorkspaceRequest) -> Result<IsolatedWorkspace, String> {
        let path = self.root.join(&request.handle);
        std::fs::create_dir_all(&path).map_err(|error| error.to_string())?;
        Ok(IsolatedWorkspace {
            branch: Some(format!("work/{}", request.handle)),
            description: Some(format!("You work in your own folder {}.", path.display())),
            ..IsolatedWorkspace::at(path)
        })
    }

    async fn remove(&self, workspace: &IsolatedWorkspace) -> Result<(), String> {
        self.removed.fetch_add(1, Ordering::SeqCst);
        std::fs::remove_dir_all(&workspace.path).map_err(|error| error.to_string())
    }
}

/// An isolated subagent works in the workspace the host's provider makes,
/// which is kept for its later runs and removed on request, and a host
/// parameter of `start_agent` reaches the host's hook.
#[tokio::test]
async fn an_isolated_subagent_works_in_its_providers_workspace() {
    let workspace = Workspace::new();
    let server = serve(vec![
        (
            "lead",
            vec![
                ("start_agent", json!({ "agent": "worker", "task": "Build it.", "isolated": true, "flavour": "spicy" })),
                wait(),
                ("stop_agent", json!({ "run": "r1", "remove_workspace": true })),
                ("message_agent", json!({ "to": "r1", "message": "More." })),
            ],
        ),
        ("r1", vec![("where", json!({}))]),
    ])
    .await;
    let provider = Arc::new(Folders {
        root: workspace.0.join("isolated"),
        ..Folders::default()
    });
    let hooked = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let config = SubagentsConfig::default()
        .workspace_provider(provider.clone())
        .start_parameter(arko_agents::ToolParameterDefinition {
            name: "flavour".to_string(),
            description: "How it tastes.".to_string(),
            param_type: arko_agents::ToolParameterType::String,
            required: false,
            is_path: false,
            flag: None,
            default_value: None,
            enum_values: None,
        })
        .hook(Arc::new({
            let hooked = hooked.clone();
            move |request: &StartRequest, config: &mut arko_agents::AgentConfig| {
                hooked
                    .lock()
                    .push(request.parameters.get("flavour").cloned());
                config.instructions.push_str(" Taste it.");
                Ok(())
            }
        }));
    let workflow = builder(&server, &workspace, config)
        .global_tool(Arc::new(Where))
        .build()
        .unwrap();
    within(workflow.run_agent("lead", "Delegate."))
        .await
        .unwrap();
    let path = workspace.0.join("isolated").join("r1");
    let lead = bodies_of(&server, "lead");
    assert!(offered(&lead[0]).contains(&"start_agent".to_string()));
    assert!(
        lead[0].contains("\"flavour\""),
        "the host's parameter is offered"
    );
    let started = result_of(&lead[1], "lead", 0);
    assert!(
        started.contains("in an isolated workspace") && started.contains("work/r1"),
        "{started}"
    );
    let worker = bodies_of(&server, "r1");
    assert!(worker[0].contains("You work in your own folder"));
    assert!(
        worker[0].contains("Taste it."),
        "the hook changed its configuration"
    );
    assert_eq!(
        result_of(&worker[1], "r1", 0),
        format!("here: {}", path.display())
    );
    assert_eq!(*hooked.lock(), [Some(json!("spicy"))]);
    let removed = result_of(&lead[3], "lead", 2);
    assert!(removed.contains("Removed r1's workspace"), "{removed}");
    assert_eq!(provider.removed.load(Ordering::SeqCst), 1);
    let refused = result_of(&lead[4], "lead", 3);
    assert!(refused.contains("workspace was removed"), "{refused}");
    let record = &workflow.subagents()[0];
    assert_eq!(record.state, SubagentState::Closed);
    assert_eq!(record.isolated.as_ref().unwrap().path, path);
}

/// A provider whose removals wait until the test lets them go on, and fail
/// when `fails` is set.
#[derive(Default)]
pub(super) struct HeldFolders {
    pub(super) root: std::path::PathBuf,
    pub(super) fails: bool,
    pub(super) removing: tokio::sync::Notify,
    pub(super) go_on: tokio::sync::Notify,
    pub(super) removed: AtomicUsize,
}

#[async_trait::async_trait]
impl WorkspaceProvider for HeldFolders {
    async fn create(&self, request: &WorkspaceRequest) -> Result<IsolatedWorkspace, String> {
        let path = self.root.join(&request.handle);
        std::fs::create_dir_all(&path).map_err(|error| error.to_string())?;
        Ok(IsolatedWorkspace::at(path))
    }

    async fn remove(&self, workspace: &IsolatedWorkspace) -> Result<(), String> {
        self.removed.fetch_add(1, Ordering::SeqCst);
        self.removing.notify_one();
        self.go_on.notified().await;
        if self.fails {
            return Err("it has changes that aren't committed".to_string());
        }
        std::fs::remove_dir_all(&workspace.path).map_err(|error| error.to_string())
    }
}

/// A workflow whose lead started r1 in an isolated workspace of `provider`
/// and waited for it to finish, saved in `run_dir` when one is given.
pub(super) async fn finished_isolated_run(
    workspace: &Workspace,
    provider: Arc<HeldFolders>,
    run_dir: Option<&std::path::Path>,
) -> (Workflow, ResponsesServer) {
    let server = serve(vec![(
        "lead",
        vec![
            (
                "start_agent",
                json!({ "agent": "worker", "task": "Build it.", "isolated": true }),
            ),
            wait(),
        ],
    )])
    .await;
    let config = SubagentsConfig::default().workspace_provider(provider);
    let mut workflow = builder(&server, workspace, config);
    if let Some(run_dir) = run_dir {
        workflow = workflow.persistence(PersistenceConfig::new(run_dir));
    }
    let workflow = workflow.build().unwrap();
    within(workflow.run_agent("lead", "Delegate."))
        .await
        .unwrap();
    assert_eq!(workflow.subagents()[0].state, SubagentState::Finished);
    (workflow, server)
}

/// A message that comes while stop_agent removes a run's workspace doesn't
/// start the run again there, and the run stays closed.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_during_a_workspace_removal_leaves_the_run_closed() {
    let workspace = Workspace::new();
    let provider = Arc::new(HeldFolders {
        root: workspace.0.join("isolated"),
        ..HeldFolders::default()
    });
    let (workflow, server) = finished_isolated_run(&workspace, provider.clone(), None).await;
    let ctx = workflow.context().clone();
    let run = workflow.subagents()[0].clone();
    let lead = run.caller_run_id;
    let stopping = tokio::spawn({
        let ctx = ctx.clone();
        async move { ctx.subagents.stop(&ctx, lead, "r1", "", true).await }
    });
    within(provider.removing.notified()).await;
    let sent = workflow.message_subagent("r1", "More.", "Your lead sent you a message:", "");
    provider.go_on.notify_one();
    let removed = within(stopping).await.unwrap().unwrap();
    assert!(removed.contains("Removed r1's workspace"), "{removed}");
    assert!(
        sent.as_ref()
            .is_err_and(|error| error.contains("workspace was removed")),
        "the run was started again in the workspace being removed: {sent:?}"
    );
    until(|| !ctx.registry.is_running(run.run_id)).await;
    assert_eq!(workflow.subagents()[0].state, SubagentState::Closed);
    assert_eq!(
        bodies_of(&server, "r1").len(),
        1,
        "r1 made no request after its run"
    );
    // A second removal is refused without asking the provider again.
    let again = ctx.subagents.stop(&ctx, lead, "r1", "", true).await;
    assert!(
        again
            .as_ref()
            .is_err_and(|error| error.contains("removed already")),
        "{again:?}"
    );
    assert_eq!(provider.removed.load(Ordering::SeqCst), 1);
}

/// A removal is saved before the workspace goes, so a workflow that ends
/// during the removal resumes with the run closed.
#[tokio::test(flavor = "multi_thread")]
async fn a_removal_is_saved_before_the_workspace_goes() {
    let workspace = Workspace::new();
    let run_dir = workspace.0.join(".run");
    let provider = Arc::new(HeldFolders {
        root: workspace.0.join("isolated"),
        ..HeldFolders::default()
    });
    let (workflow, _server) =
        finished_isolated_run(&workspace, provider.clone(), Some(&run_dir)).await;
    let ctx = workflow.context().clone();
    let lead = workflow.subagents()[0].caller_run_id;
    let removal = tokio::spawn({
        let ctx = ctx.clone();
        async move { ctx.subagents.stop(&ctx, lead, "r1", "", true).await }
    });
    within(provider.removing.notified()).await;
    let latest = std::fs::read_to_string(run_dir.join("latest-checkpoint")).unwrap();
    let saved =
        crate::persistence::PersistenceManager::load_checkpoint(&run_dir.join(latest.trim()))
            .await
            .unwrap();
    provider.go_on.notify_one();
    within(removal).await.unwrap().unwrap();
    let state = saved.subagents.map(|board| board.runs[0].state);
    assert_eq!(
        state,
        Some(SubagentState::Closed),
        "a workflow that ended while the workspace was removed would resume the run"
    );
}

/// A stop_agent call dropped while its removal is saved, before the provider
/// is asked, leaves the run as it was.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_dropped_while_its_removal_is_saved_leaves_the_run_as_it_was() {
    let workspace = Workspace::new();
    let run_dir = workspace.0.join(".run");
    let provider = Arc::new(HeldFolders {
        root: workspace.0.join("isolated"),
        ..HeldFolders::default()
    });
    let (workflow, _server) =
        finished_isolated_run(&workspace, provider.clone(), Some(&run_dir)).await;
    // The saves the run's end started are written by now, so the next is
    // the removal's.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let ctx = workflow.context().clone();
    let run = workflow.subagents()[0].clone();
    let lead = run.caller_run_id;
    let pause = ctx.persistence.as_ref().unwrap().pause_next_build();
    let removal = tokio::spawn({
        let ctx = ctx.clone();
        async move { ctx.subagents.stop(&ctx, lead, "r1", "", true).await }
    });
    within(pause.reached.notified()).await;
    removal.abort();
    assert!(removal.await.unwrap_err().is_cancelled());
    pause.resume.notify_one();
    provider.go_on.notify_one();
    assert_eq!(provider.removed.load(Ordering::SeqCst), 0);
    let state = workflow.subagents()[0].state;
    let again = within(ctx.subagents.stop(&ctx, lead, "r1", "", true)).await;
    assert!(
        state == SubagentState::Finished && again.is_ok(),
        "the provider was never asked, the run is {state:?}, the workspace exists: {}, and a second stop gave {again:?}",
        run.workspace.is_dir()
    );
}

/// A removal that can't be saved leaves the workspace, and the run as it
/// was.
#[tokio::test(flavor = "multi_thread")]
async fn a_removal_that_cant_be_saved_leaves_the_workspace() {
    let workspace = Workspace::new();
    let run_dir = workspace.0.join(".run");
    let provider = Arc::new(HeldFolders {
        root: workspace.0.join("isolated"),
        ..HeldFolders::default()
    });
    let (workflow, _server) =
        finished_isolated_run(&workspace, provider.clone(), Some(&run_dir)).await;
    let ctx = workflow.context().clone();
    let run = workflow.subagents()[0].clone();
    // A file where the checkpoints go, so none can be written.
    std::fs::remove_dir_all(&run_dir).unwrap();
    std::fs::write(&run_dir, "").unwrap();
    provider.go_on.notify_one();
    let removed = within(ctx.subagents.stop(&ctx, run.caller_run_id, "r1", "", true)).await;
    assert!(
        removed
            .as_ref()
            .is_err_and(|error| error.contains("couldn't be saved")),
        "{removed:?}"
    );
    assert_eq!(provider.removed.load(Ordering::SeqCst), 0);
    assert!(run.workspace.is_dir());
    assert_eq!(workflow.subagents()[0].state, SubagentState::Finished);
}

/// A lead's stop_agent call saves the workflow and removes the workspace
/// from inside the lead's own run.
#[tokio::test(flavor = "multi_thread")]
async fn a_leads_stop_agent_removes_a_workspace_in_a_workflow_that_saves() {
    let workspace = Workspace::new();
    let provider = Arc::new(HeldFolders {
        root: workspace.0.join("isolated"),
        ..HeldFolders::default()
    });
    provider.go_on.notify_one();
    let server = serve(vec![(
        "lead",
        vec![
            (
                "start_agent",
                json!({ "agent": "worker", "task": "Build it.", "isolated": true }),
            ),
            wait(),
            (
                "stop_agent",
                json!({ "run": "r1", "remove_workspace": true }),
            ),
        ],
    )])
    .await;
    let config = SubagentsConfig::default().workspace_provider(provider.clone());
    let workflow = builder(&server, &workspace, config)
        .persistence(PersistenceConfig::new(workspace.0.join(".run")))
        .build()
        .unwrap();
    within(workflow.run_agent("lead", "Delegate."))
        .await
        .unwrap();
    assert_eq!(provider.removed.load(Ordering::SeqCst), 1);
    assert_eq!(workflow.subagents()[0].state, SubagentState::Closed);
}

/// A removal that fails leaves the run as it was, and a message continues
/// it.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_removal_leaves_the_run_as_it_was() {
    let workspace = Workspace::new();
    let provider = Arc::new(HeldFolders {
        root: workspace.0.join("isolated"),
        fails: true,
        ..HeldFolders::default()
    });
    let (workflow, server) = finished_isolated_run(&workspace, provider.clone(), None).await;
    let ctx = workflow.context().clone();
    let lead = workflow.subagents()[0].caller_run_id;
    provider.go_on.notify_one();
    let removed = within(ctx.subagents.stop(&ctx, lead, "r1", "", true)).await;
    assert!(
        removed
            .as_ref()
            .is_err_and(|error| error.contains("aren't committed")),
        "{removed:?}"
    );
    assert_eq!(workflow.subagents()[0].state, SubagentState::Finished);
    let sent = workflow.message_subagent("r1", "More.", "Your lead sent you a message:", "");
    assert!(sent.is_ok(), "{sent:?}");
    until(|| bodies_of(&server, "r1").len() == 2).await;
}

/// The host can't continue a run while stop_agent removes its workspace,
/// so the run makes no request there.
#[tokio::test(flavor = "multi_thread")]
async fn a_host_continuation_cannot_start_a_run_while_its_workspace_is_removed() {
    let workspace = Workspace::new();
    let provider = Arc::new(HeldFolders {
        root: workspace.0.join("isolated"),
        ..HeldFolders::default()
    });
    let (workflow, server) = finished_isolated_run(&workspace, provider.clone(), None).await;
    let run = workflow.subagents()[0].clone();
    let previous = workflow.agent_result(run.run_id).unwrap();
    let ctx = workflow.context().clone();
    let removal = tokio::spawn(async move {
        ctx.subagents
            .stop(&ctx, run.caller_run_id, "r1", "", true)
            .await
    });
    within(provider.removing.notified()).await;
    let continued = within(workflow.continue_agent(&previous, "More.")).await;
    provider.go_on.notify_one();
    within(removal).await.unwrap().unwrap();
    assert!(
        matches!(
            &continued,
            Err(crate::WorkflowError::BuilderInvalid(error)) if error.contains("workspace was removed")
        ),
        "a run was continued during its workspace's removal: {:?}",
        continued.as_ref().map(|result| &result.status)
    );
    assert_eq!(bodies_of(&server, "r1").len(), 1, "r1 made no request");
}

/// The host can't continue a run whose workspace was removed, also after
/// the workflow resumed from a checkpoint.
#[tokio::test(flavor = "multi_thread")]
async fn a_host_continuation_cannot_start_a_closed_run() {
    let workspace = Workspace::new();
    let run_dir = workspace.0.join(".run");
    let provider = Arc::new(HeldFolders {
        root: workspace.0.join("isolated"),
        ..HeldFolders::default()
    });
    let server = serve(vec![(
        "lead",
        vec![
            (
                "start_agent",
                json!({ "agent": "worker", "task": "Build it.", "isolated": true }),
            ),
            wait(),
        ],
    )])
    .await;
    let config = || SubagentsConfig::default().workspace_provider(provider.clone());
    let workflow = builder(&server, &workspace, config())
        .persistence(PersistenceConfig::new(&run_dir))
        .build()
        .unwrap();
    within(workflow.run_agent("lead", "Delegate."))
        .await
        .unwrap();
    let run = workflow.subagents()[0].clone();
    let previous = workflow.agent_result(run.run_id).unwrap();
    provider.go_on.notify_one();
    let ctx = workflow.context();
    let removed = within(ctx.subagents.stop(ctx, run.caller_run_id, "r1", "", true))
        .await
        .unwrap();
    assert!(removed.contains("Removed r1's workspace"), "{removed}");
    let refused = |continued: &Result<AgentResult, crate::WorkflowError>| {
        matches!(
            continued,
            Err(crate::WorkflowError::BuilderInvalid(error)) if error.contains("workspace was removed")
        )
    };
    let continued = within(workflow.continue_agent(&previous, "More.")).await;
    assert!(
        refused(&continued),
        "a closed run was continued: {:?}",
        continued.as_ref().map(|result| &result.status)
    );
    workflow.checkpoint().await.unwrap();
    drop(workflow);

    let latest = std::fs::read_to_string(run_dir.join("latest-checkpoint")).unwrap();
    let resumed = builder(&server, &workspace, config())
        .persistence(PersistenceConfig::new(&run_dir))
        .resume_from(run_dir.join(latest.trim()))
        .build()
        .unwrap();
    assert_eq!(resumed.subagents()[0].state, SubagentState::Closed);
    let continued = within(resumed.continue_agent(&previous, "More.")).await;
    assert!(
        refused(&continued),
        "a closed run was continued after a resume: {:?}",
        continued.as_ref().map(|result| &result.status)
    );
    assert_eq!(bodies_of(&server, "r1").len(), 1, "r1 made no request");
}

/// The user messages a request sends, joined.
fn user_text(body: &str) -> String {
    let body: Value = serde_json::from_str(body).unwrap();
    let mut text = Vec::new();
    for item in body["input"].as_array().unwrap() {
        if item["role"] != "user" {
            continue;
        }
        match &item["content"] {
            Value::String(content) => text.push(content.clone()),
            Value::Array(parts) => text.extend(
                parts
                    .iter()
                    .filter_map(|part| part["text"].as_str().map(str::to_string)),
            ),
            _ => {}
        }
    }
    text.join("\n")
}

/// The host's start context comes first in a run's first message, with the
/// task under its own heading after it, and is asked for as each run
/// starts, and a run it gives none (or blank text) starts as without it. A
/// handover restates it with the task.
#[tokio::test]
async fn the_hosts_start_context_opens_the_first_message() {
    let server = ResponsesServer::start(|_, body| {
        let role = role(body);
        let turn = turn(body);
        let id = format!("{role}_{turn}");
        let text = user_text(body);
        Some(match role.as_str() {
            "lead" => match turn {
                0 => tool_call_turn(
                    &id,
                    "start_agent",
                    json!({ "agent": "worker", "task": "Count the files." }),
                ),
                1 => tool_call_turn(
                    &id,
                    "start_agent",
                    json!({ "agent": "worker", "task": "Sort the files." }),
                ),
                2 | 3 => tool_call_turn(&id, "wait_for_agents", json!({})),
                _ => tool_call_turn(&id, "complete_task", json!({ "summary": "lead done" })),
            },
            "r1" if text.contains("# Handover report") => {
                tool_call_turn(&id, "complete_task", json!({ "summary": "Counted." }))
            }
            "r1" if text.contains("Your conversation is getting long") => tool_call_turn(
                &id,
                "handover_report",
                json!({ "report": "REPORT: counted half." }),
            ),
            // Under the handover size, then over it.
            "r1" => tool_call_turn(&id, "where", json!({})).replace(
                "\"input_tokens\":10",
                if turn == 0 {
                    "\"input_tokens\":5000"
                } else {
                    "\"input_tokens\":20000"
                },
            ),
            _ => tool_call_turn(&id, "complete_task", json!({ "summary": "Sorted." })),
        })
    })
    .await;
    let workspace = Workspace::new();
    let asked = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let config = SubagentsConfig::default().start_context(Arc::new({
        let asked = asked.clone();
        move |request: &StartRequest| {
            asked
                .lock()
                .push((request.handle.clone(), request.agent.clone()));
            Some(if request.handle == "r1" {
                "# Project rules\n\nUse tabs.\n".to_string()
            } else {
                "  \n".to_string()
            })
        }
    }));
    let mut worker = agent_config("Worker");
    worker.handover = Some(arko_agents::HandoverConfig::at_input_tokens(10_000));
    let workflow = builder_with(&server, &workspace, config, worker)
        .global_tool(Arc::new(Where))
        .build()
        .unwrap();
    within(workflow.run_agent("lead", "Delegate."))
        .await
        .unwrap();
    until(|| {
        workflow
            .subagents()
            .iter()
            .all(|run| run.state == SubagentState::Finished)
    })
    .await;
    assert_eq!(
        *asked.lock(),
        [
            ("r1".to_string(), "worker".to_string()),
            ("r2".to_string(), "worker".to_string())
        ]
    );
    let first = bodies_of(&server, "r1");
    let opening = user_text(&first[0]);
    assert!(
        opening.contains(
            "# Project rules\n\nUse tabs.\n\n# Your task\n\nCount the files.\n\n# Working as an agent run\nYou are agent run r1,"
        ),
        "{opening}"
    );
    // The fresh conversation after the handover restates it, once.
    let fresh = user_text(first.last().unwrap());
    assert!(fresh.contains("REPORT: counted half."), "{fresh}");
    assert_eq!(fresh.matches("Use tabs.").count(), 1, "{fresh}");
    assert!(
        fresh.contains("# Project rules\n\nUse tabs.\n\n# Your task\n\nCount the files."),
        "{fresh}"
    );
    let second = user_text(&bodies_of(&server, "r2")[0]);
    assert!(
        second.contains("Sort the files.\n\n# Working as an agent run\nYou are agent run r2,"),
        "{second}"
    );
    assert!(!second.contains("# Your task"), "{second}");
    // The record keeps the task as the lead gave it.
    assert_eq!(workflow.subagents()[0].task, "Count the files.");
}

/// A subagent running when its workflow stops comes back from the
/// checkpoint stopped, with its lead's knowledge of it, and
/// `resume_subagents` relaunches it where it was. The news that it stopped,
/// which the lead hadn't received, is withdrawn, and its report then
/// reaches its lead alone.
#[tokio::test]
async fn subagents_survive_a_stop_and_a_resume() {
    let server = ResponsesServer::start(|_, body| {
        let role = role(body);
        let turn = turn(body);
        let id = format!("{role}_{turn}");
        Some(match (role.as_str(), turn) {
            ("lead", 0) => tool_call_turn(
                &id,
                "start_agent",
                json!({ "agent": "worker", "task": "Work on." }),
            ),
            ("lead", 1) => tool_call_turn(&id, "gate", json!({})),
            ("r1", _) if body.contains("has now been reopened") => {
                tool_call_turn(&id, "complete_task", json!({ "summary": "Done at last." }))
            }
            ("r1", _) => tool_call_turn(&id, "gate", json!({})),
            _ => tool_call_turn(&id, "complete_task", json!({ "summary": "lead done" })),
        })
    })
    .await;
    let workspace = Workspace::new();
    let run_dir = workspace.0.join(".run");
    let gate = Arc::new(Gate::default());
    let workflow = Arc::new(
        builder(&server, &workspace, SubagentsConfig::default())
            .global_tool(gate.clone())
            .persistence(PersistenceConfig::new(&run_dir))
            .build()
            .unwrap(),
    );
    let run = tokio::spawn({
        let workflow = workflow.clone();
        async move { workflow.run_agent("lead", "Delegate.").await }
    });
    until(|| gate.calls.load(Ordering::SeqCst) == 2).await;
    workflow.stop(crate::StopRequest::operator("closing"));
    let _ = within(run).await.unwrap();
    until(|| workflow.active_subagents().is_empty()).await;
    workflow.checkpoint().await.unwrap();
    drop(workflow);

    let latest = std::fs::read_to_string(run_dir.join("latest-checkpoint")).unwrap();
    let gate = Arc::new(Gate::default());
    let resumed = builder(&server, &workspace, SubagentsConfig::default())
        .global_tool(gate.clone())
        .persistence(PersistenceConfig::new(&run_dir))
        .resume_from(run_dir.join(latest.trim()))
        .build()
        .unwrap();
    let records = resumed.subagents();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].state, SubagentState::Stopped);
    // Left to `resume_subagents`, not to the host's restart of its own runs.
    assert!(
        resumed
            .stopped_runs()
            .iter()
            .all(|run| run.result.agent_name == "lead")
    );
    let lead = resumed
        .stopped_runs()
        .into_iter()
        .find(|run| run.result.agent_name == "lead")
        .unwrap();
    let stopped = |news: &[MailItem]| news.iter().any(|item| item.kind == MailKind::Stopped);
    let news = resumed.pending_news(lead.result.agent_run_id);
    assert!(stopped(&news), "the stop's news: {news:?}");
    assert_eq!(resumed.resume_subagents(), ["r1"]);
    let news = resumed.pending_news(lead.result.agent_run_id);
    assert!(!stopped(&news), "withdrawn: {news:?}");
    until(|| resumed.subagents()[0].state == SubagentState::Finished).await;
    let news = resumed.pending_news(lead.result.agent_run_id);
    let bodies: Vec<&str> = news.iter().map(|item| item.body.as_str()).collect();
    assert_eq!(bodies, ["Done at last."]);
}

/// A subagent that finished before a resume goes on from its own task when
/// it is messaged after it, though the resume didn't read that task, and its
/// next report reaches its lead.
#[tokio::test]
async fn a_finished_subagent_goes_on_from_its_task_after_a_resume() {
    let server = serve(vec![
        (
            "lead",
            vec![(
                "start_agent",
                json!({ "agent": "worker", "task": "Count the files." }),
            )],
        ),
        (
            "r1",
            vec![("complete_task", json!({ "summary": "First report." }))],
        ),
    ])
    .await;
    let workspace = Workspace::new();
    let run_dir = workspace.0.join(".run");
    let build = |resume: Option<std::path::PathBuf>| {
        let builder = builder(&server, &workspace, SubagentsConfig::default())
            .persistence(PersistenceConfig::new(&run_dir));
        match resume {
            Some(checkpoint) => builder.resume_from(checkpoint),
            None => builder,
        }
        .build()
        .unwrap()
    };
    let workflow = build(None);
    let lead = within(workflow.run_agent("lead", "Delegate."))
        .await
        .unwrap();
    until(|| workflow.subagents()[0].state == SubagentState::Finished).await;
    workflow.checkpoint().await.unwrap();
    drop(workflow);

    let latest = std::fs::read_to_string(run_dir.join("latest-checkpoint")).unwrap();
    let checkpoint = run_dir.join(latest.trim());
    let resumed = build(Some(checkpoint.clone()));
    let records = resumed.subagents();
    assert_eq!(records[0].state, SubagentState::Finished);
    assert_eq!(records[0].report.as_deref(), Some("First report."));
    // Changed after the build, so its continuation has the change.
    let state: Value =
        serde_json::from_str(&std::fs::read_to_string(&checkpoint).unwrap()).unwrap();
    let record = state["agent_runs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|record| record["agent_name"] == "worker")
        .unwrap();
    let file = run_dir.join(record["task_file"].as_str().unwrap());
    let task = std::fs::read_to_string(&file).unwrap();
    std::fs::write(
        &file,
        task.replace("Count the files.", "Count the files lazily."),
    )
    .unwrap();
    resumed
        .message_subagent("r1", "Once more.", "Your lead sent you a message:", "")
        .unwrap();
    until(|| resumed.subagents()[0].report.as_deref() == Some("r1 done")).await;
    let requests = bodies_of(&server, "r1");
    let last = requests.last().unwrap();
    assert!(last.contains("Count the files lazily.") && last.contains("Once more."));
    let news = resumed.pending_news(lead.agent_run_id);
    assert!(news.iter().any(|item| item.body == "r1 done"), "{news:?}");
}

/// A run keeps its group through a resume, and one started in that group
/// after it is linked with it.
#[tokio::test]
async fn a_group_holds_after_a_resume() {
    let server = serve(vec![(
        "lead",
        vec![(
            "start_agent",
            json!({ "agent": "worker", "task": "Count the files.", "group": "team" }),
        )],
    )])
    .await;
    let workspace = Workspace::new();
    let run_dir = workspace.0.join(".run");
    let build = |resume: Option<std::path::PathBuf>| {
        let builder = builder(&server, &workspace, SubagentsConfig::default())
            .persistence(PersistenceConfig::new(&run_dir));
        match resume {
            Some(checkpoint) => builder.resume_from(checkpoint),
            None => builder,
        }
        .build()
        .unwrap()
    };
    let workflow = build(None);
    let lead = within(workflow.run_agent("lead", "Delegate."))
        .await
        .unwrap();
    until(|| workflow.subagents()[0].state == SubagentState::Finished).await;
    workflow.checkpoint().await.unwrap();
    drop(workflow);

    let latest = std::fs::read_to_string(run_dir.join("latest-checkpoint")).unwrap();
    let resumed = build(Some(run_dir.join(latest.trim())));
    assert_eq!(resumed.subagents()[0].group.as_deref(), Some("team"));
    let ctx = resumed.context();
    let started = ctx
        .subagents
        .start(
            ctx,
            lead.agent_run_id,
            "lead",
            0,
            &workspace.0,
            "worker",
            "Count them again.",
            None,
            false,
            None,
            Some("team"),
            BTreeMap::new(),
        )
        .await
        .unwrap();
    assert!(
        started.contains("It's in group `team` with r1"),
        "{started}"
    );
    let runs = resumed.subagents();
    assert_eq!(runs[0].peers, vec![runs[1].run_id]);
    assert_eq!(runs[1].peers, vec![runs[0].run_id]);
}

/// Background runs need workflow services, and host parameters may not
/// take `start_agent`'s own names, and a host tool may not take a subagent
/// tool's name.
#[test]
fn the_builder_checks_the_subagents_configuration() {
    let build = |builder: WorkflowBuilder| builder.build().err().map(|error| error.to_string());
    let base = || {
        Workflow::builder()
            .name("subagents-test")
            .workspace(std::env::temp_dir())
            .llm_client(Arc::new(arko_ai::LLMClient::new()))
            .agent("lead", agent_config("Lead"))
            .agent("worker", agent_config("Worker"))
    };
    let error = build(base().subagents(SubagentsConfig::default())).unwrap();
    assert!(error.contains("need workflow_services"), "{error}");
    let services = || {
        WorkflowServicesConfig::default()
            .allow_caller("lead")
            .allow_target("worker")
    };
    let clash = arko_agents::ToolParameterDefinition {
        name: "task".to_string(),
        description: String::new(),
        param_type: arko_agents::ToolParameterType::String,
        required: false,
        is_path: false,
        flag: None,
        default_value: None,
        enum_values: None,
    };
    let error = build(
        base()
            .workflow_services(services())
            .subagents(SubagentsConfig::default().start_parameter(clash)),
    )
    .unwrap();
    assert!(error.contains("already has a parameter 'task'"), "{error}");
    let message_clash = arko_agents::ToolParameterDefinition {
        name: "to".to_string(),
        description: String::new(),
        param_type: arko_agents::ToolParameterType::String,
        required: false,
        is_path: false,
        flag: None,
        default_value: None,
        enum_values: None,
    };
    let error = build(
        base()
            .workflow_services(services())
            .subagents(SubagentsConfig::default().message_parameter(message_clash)),
    )
    .unwrap();
    assert!(
        error.contains("message_agent already has a parameter 'to'"),
        "{error}"
    );
    let confirm = arko_agents::ToolParameterDefinition {
        name: "confirm_uncached".to_string(),
        description: "Continue even if the cache expired.".to_string(),
        param_type: arko_agents::ToolParameterType::Bool,
        required: false,
        is_path: false,
        flag: None,
        default_value: None,
        enum_values: None,
    };
    let error = build(
        base().workflow_services(services()).subagents(
            SubagentsConfig::default()
                .message_parameter(confirm.clone())
                .message_parameter(confirm.clone()),
        ),
    )
    .unwrap();
    assert!(
        error.contains("message_agent parameter 'confirm_uncached' is added twice"),
        "{error}"
    );
    assert!(
        build(
            base()
                .workflow_services(services())
                .subagents(SubagentsConfig::default().message_parameter(confirm))
        )
        .is_none()
    );
}

/// Saved mail and records load from JSON with only their required fields.
#[test]
fn a_snapshot_loads_with_defaults() {
    let snapshot: SubagentsSnapshot = serde_json::from_value(json!({})).unwrap();
    assert_eq!(snapshot, SubagentsSnapshot::default());
    let item: MailItem = serde_json::from_value(json!({
        "id": 3, "to": uuid::Uuid::nil(), "from": "host", "kind": "message",
        "heading": "h", "body": "b", "at": "2026-01-01T00:00:00Z",
    }))
    .unwrap();
    assert_eq!(item.delivered_at, None);
    assert_eq!(item.text(), "[mail 3] h\n\nb\n\n[end of mail 3]");
    let long = MailItem {
        body: "x".repeat(MAX_MAIL_BYTES + 10),
        file: Some("/tmp/mail-3.md".into()),
        ..item
    };
    let excerpt = long.excerpt();
    assert!(excerpt.len() < MAX_MAIL_BYTES);
    assert!(excerpt.contains("the whole text is in /tmp/mail-3.md"));
    assert!(excerpt.find("[end of mail 3]") > excerpt.find("cut here"));
    let _ = AgentRunStatus::Completed;
}

/// A lead cut back to before the message whose turn started a subagent
/// (`ContinueOptions::cut_back_to`) abandoned that timeline. The subagent
/// is detached, and its report, waiting for the lead, isn't given to the
/// cut conversation. It stays in the subagent's record.
#[tokio::test]
async fn a_cut_back_lead_gets_no_mail_from_a_subagent_it_no_longer_started() {
    let server = ResponsesServer::start(|_, body| {
        let id = format!("{}_{}", role(body), turn(body));
        Some(match (role(body).as_str(), turn(body)) {
            ("lead", _) if body.contains("Something else.") => tool_call_turn(
                &id,
                "complete_task",
                json!({ "summary": "lead done again" }),
            ),
            ("lead", 1) => {
                let (tool, arguments) = start("Count the files.");
                tool_call_turn(&id, tool, arguments)
            }
            ("lead", _) => tool_call_turn(&id, "complete_task", json!({ "summary": "lead done" })),
            (_, _) => tool_call_turn(
                &id,
                "complete_task",
                json!({ "summary": "There are 3 files." }),
            ),
        })
    })
    .await;
    let workspace = Workspace::new();
    let workflow = builder(&server, &workspace, SubagentsConfig::default())
        .build()
        .unwrap();
    let first = within(workflow.run_agent("lead", "First.")).await.unwrap();
    let delegated = within(workflow.continue_agent(&first, "Delegate the count."))
        .await
        .unwrap();
    until(|| {
        workflow
            .subagents()
            .first()
            .is_some_and(|record| record.state == SubagentState::Finished)
    })
    .await;
    let index = delegated
        .task()
        .unwrap()
        .user_turns()
        .iter()
        .find(|turn| turn.text.starts_with("Delegate the count."))
        .unwrap()
        .index;
    let again = within(workflow.continue_agent_with(
        &delegated,
        "Something else.",
        crate::ContinueOptions::new().cut_back_to(index),
    ))
    .await
    .unwrap();
    assert_eq!(again.summary, "lead done again");
    let last = bodies_of(&server, "lead").last().unwrap().clone();
    assert!(!last.contains("There are 3 files."), "{last}");
    assert!(!last.contains("Count the files."), "{last}");
    let records = workflow.subagents();
    assert!(records[0].detached);
    assert_eq!(records[0].report.as_deref(), Some("There are 3 files."));
    // The check at the end of the lead's run leaves the report set aside.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(workflow.pending_news(again.agent_run_id).is_empty());
}

/// A subagent's prompt cache is refreshed with the tools of its own
/// requests, which its depth decides. A subagent that may itself start
/// subagents is offered no `start_agent` at the deepest level, and neither
/// is its refresh.
#[tokio::test]
async fn a_subagent_s_refresh_offers_the_tools_of_its_depth() {
    use crate::test_support::Reply;
    let scripts = HashMap::from([
        ("lead".to_string(), vec![start("Count the files."), wait()]),
        ("r1".to_string(), vec![complete("There are 3 files.")]),
    ]);
    let server = ResponsesServer::start_async(move |_, body| {
        let request: Value = serde_json::from_str(&body).unwrap();
        let reply = if request["stream"] == json!(false) {
            Reply::Status {
                status: 200,
                retry_after: None,
                body: json!({
                    "id": "resp_r", "object": "response", "created_at": 0,
                    "status": "completed", "model": "gpt-5.6-luna",
                    "output": [{"type": "message", "id": "m1", "status": "completed",
                                "role": "assistant",
                                "content": [{"type": "output_text", "text": "ok",
                                             "annotations": []}]}],
                    "usage": {"input_tokens": 100, "output_tokens": 1},
                })
                .to_string(),
            }
        } else {
            let (role, turn) = (role(&body), turn(&body));
            let id = format!("{role}_{turn}");
            Reply::Stream(match scripts.get(&role).and_then(|steps| steps.get(turn)) {
                Some((tool, arguments)) => tool_call_turn(&id, tool, arguments.clone()),
                None => tool_call_turn(&id, "complete_task", json!({"summary": "done"})),
            })
        };
        Box::pin(async move { Some(reply) })
    })
    .await;
    let workspace = Workspace::new();
    let workflow = Workflow::builder()
        .name("subagents-test")
        .workspace(&workspace.0)
        .llm_client(Arc::new(server.client()))
        .agent("lead", agent_config("Lead"))
        .agent("worker", agent_config("Worker"))
        .workflow_services(
            WorkflowServicesConfig::default()
                .allow_caller("lead")
                .allow_caller("worker")
                .allow_target("worker"),
        )
        .subagents(SubagentsConfig::default())
        .build()
        .unwrap();
    within(workflow.run_agent("lead", "Delegate the count."))
        .await
        .unwrap();
    let run = workflow.subagents()[0].run_id;
    let result = workflow.agent_result(run).unwrap();
    workflow.refresh_prompt_cache(&result).await.unwrap();
    let worker = bodies_of(&server, "r1");
    let (own, refresh) = (&worker[worker.len() - 2], &worker[worker.len() - 1]);
    assert!(refresh.contains("\"stream\":false"), "{refresh}");
    assert!(!offered(own).contains(&"start_agent".to_string()));
    assert_eq!(offered(refresh), offered(own));
}

/// A cut back detaches only the subagents the lead started in the messages
/// it removes. One started before a handover replaced the conversation
/// isn't in them. It stays attached, and its answer to the lead's next
/// message reaches the lead.
#[tokio::test]
async fn a_cut_after_a_handover_keeps_the_subagents_started_before_it() {
    const REPORT: &str = "HANDOVER-REPORT: r1 counts the files.";
    let calls = Arc::new(AtomicUsize::new(0));
    let after_cut = Arc::new(AtomicUsize::new(0));
    let server = ResponsesServer::start(move |_, body| {
        let id = format!("{}_{}", role(body), calls.fetch_add(1, Ordering::SeqCst));
        if role(body) == "r1" {
            let summary = if body.contains("Count again.") {
                "There are 4 files."
            } else {
                "There are 3 files."
            };
            return Some(complete_turn(&id, summary));
        }
        Some(
            if body.contains("Your conversation is getting long") && !body.contains(REPORT) {
                tool_call_turn(&id, "handover_report", json!({ "report": REPORT }))
            } else if body.contains("Something else.") {
                match after_cut.fetch_add(1, Ordering::SeqCst) {
                    0 => tool_call_turn(
                        &id,
                        "message_agent",
                        json!({ "to": "r1", "message": "Count again." }),
                    ),
                    1 => tool_call_turn(&id, "wait_for_agents", json!({ "runs": "r1" })),
                    _ => complete_turn(&id, "lead done again"),
                }
            } else if body.contains("Second.") {
                complete_turn(&id, "second done")
            } else if body.contains(REPORT) {
                complete_turn(&id, "lead done after the handover")
            } else if turn(body) == 0 {
                let (tool, arguments) = start("Count the files.");
                tool_call_turn(&id, tool, arguments)
            } else {
                // The conversation grows over the handover's size.
                tool_call_turn(&id, "list_agents", json!({}))
                    .replace("\"input_tokens\":10", "\"input_tokens\":5000")
            },
        )
    })
    .await;
    let workspace = Workspace::new();
    let mut lead = agent_config("Lead");
    lead.handover = Some(arko_agents::HandoverConfig::at_input_tokens(1_000));
    let workflow = Workflow::builder()
        .name("subagents-test")
        .workspace(&workspace.0)
        .llm_client(Arc::new(server.client()))
        .agent("lead", lead)
        .agent("worker", agent_config("Worker"))
        .workflow_services(
            WorkflowServicesConfig::default()
                .allow_caller("lead")
                .allow_target("worker"),
        )
        .subagents(SubagentsConfig::default())
        .build()
        .unwrap();
    let first = within(workflow.run_agent("lead", "First.")).await.unwrap();
    assert_eq!(first.task().unwrap().handovers.len(), 1);
    let second = within(workflow.continue_agent(&first, "Second."))
        .await
        .unwrap();
    until(|| {
        workflow
            .subagents()
            .first()
            .is_some_and(|record| record.state == SubagentState::Finished)
    })
    .await;
    let index = second
        .task()
        .unwrap()
        .user_turns()
        .iter()
        .find(|turn| turn.text.starts_with("Second."))
        .unwrap()
        .index;
    let again = within(workflow.continue_agent_with(
        &second,
        "Something else.",
        crate::ContinueOptions::new().cut_back_to(index),
    ))
    .await
    .unwrap();
    assert_eq!(again.summary, "lead done again");
    assert!(!workflow.subagents()[0].detached);
    let last = bodies_of(&server, "lead").last().unwrap().clone();
    assert!(last.contains("There are 4 files."), "{last}");
}

/// Moving `wait_for_agents` to the background ends it, and so does context
/// that arrives for the run, each after the reports it collected. Context
/// that is a note the user typed, which the runtime handed over but the
/// model hasn't read, ends it as a note's arrival.
#[tokio::test]
async fn a_wait_ends_when_moved_or_when_context_arrives() {
    // r1 works until the server is dropped, and r2 finishes at once.
    let server = ResponsesServer::start(|_, body| match role(body).as_str() {
        "r2" => Some(tool_call_turn(
            "r2_0",
            "complete_task",
            json!({ "summary": "r2 found it" }),
        )),
        _ => None,
    })
    .await;
    let workspace = Workspace::new();
    let workflow = builder(&server, &workspace, SubagentsConfig::default())
        .build()
        .unwrap();
    let ctx = workflow.context();
    let lead = uuid::Uuid::new_v4();
    for task in ["Search slowly.", "Search quickly."] {
        ctx.subagents
            .start(
                ctx,
                lead,
                "lead",
                0,
                &workspace.0,
                "worker",
                task,
                None,
                false,
                None,
                None,
                std::collections::BTreeMap::new(),
            )
            .await
            .unwrap();
    }
    until(|| {
        workflow
            .subagents()
            .iter()
            .any(|run| run.handle == "r2" && run.state == SubagentState::Finished)
    })
    .await;
    let tool = WaitForAgentsTool::new(ctx.clone(), "lead".into(), Arc::new(server.client()));
    assert_eq!(tool.background_mode(), arko_agents::ToolBackground::Own);
    let all = HashMap::from([("all".to_string(), json!(true))]);

    let moves = arko_agents::MoveSource::new();
    let mut task_context = TaskContext::new(lead, "lead", "", &workspace.0);
    task_context.moved = moves.signal();
    let (result, ()) = tokio::join!(tool.execute(&task_context, all.clone()), async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        moves.fire();
    });
    let result = result.unwrap();
    assert!(result.contains("r2 found it"), "{result}");
    assert!(
        result.starts_with(&format!("{} Still running: r1.", board::WAIT_MOVED)),
        "{result}"
    );

    for note in [false, true] {
        let arrivals = arko_agents::ContextSource::new();
        let mut task_context = TaskContext::new(lead, "lead", "", &workspace.0);
        task_context.context_arrived = arrivals.signal();
        let (result, ()) = within(async {
            tokio::join!(tool.execute(&task_context, all.clone()), async {
                tokio::time::sleep(Duration::from_millis(100)).await;
                arrivals.set_note_waits(note);
                arrivals.notify();
            })
        })
        .await;
        let said = if note {
            board::NOTE_ARRIVED
        } else {
            board::CONTEXT_ARRIVED
        };
        assert_eq!(result.unwrap(), format!("{said} Still running: r1."));
    }
}

/// A turn context source with nothing of its own, for `WithNotes`.
struct Nothing;

impl arko_agents::TurnContextSource for Nothing {
    fn turn_context(&self, _task_id: uuid::Uuid) -> Option<String> {
        None
    }
}

/// A wait for some runs goes on while another run's report waits in the
/// mailbox, although the call's signal reads the lead's turn context
/// source, which holds that report and wakes other calls with it. A note for
/// the lead ends the wait, and the report stays for the next update.
#[tokio::test]
async fn a_wait_for_some_runs_goes_on_while_the_others_mail_waits() {
    // r1 works until the server is dropped, and r2 finishes at once.
    let server = ResponsesServer::start(|_, body| match role(body).as_str() {
        "r2" => Some(tool_call_turn(
            "r2_0",
            "complete_task",
            json!({ "summary": "r2 found it" }),
        )),
        _ => None,
    })
    .await;
    let workspace = Workspace::new();
    let workflow = builder(&server, &workspace, SubagentsConfig::default())
        .build()
        .unwrap();
    let ctx = workflow.context();
    let lead = uuid::Uuid::new_v4();
    for task in ["Search slowly.", "Search quickly."] {
        ctx.subagents
            .start(
                ctx,
                lead,
                "lead",
                0,
                &workspace.0,
                "worker",
                task,
                None,
                false,
                None,
                None,
                std::collections::BTreeMap::new(),
            )
            .await
            .unwrap();
    }
    until(|| {
        workflow
            .subagents()
            .iter()
            .any(|run| run.handle == "r2" && run.state == SubagentState::Finished)
    })
    .await;
    let source: Arc<dyn arko_agents::TurnContextSource> = Arc::new(crate::notes::WithNotes {
        inner: Nothing,
        context: ctx.clone(),
        agent_name: "lead".into(),
        review: false,
    });
    let mut task_context = TaskContext::new(lead, "lead", "", &workspace.0);
    task_context.context_arrived = arko_agents::ContextSource::new()
        .signal()
        .with_updates(&source, lead);
    assert!(
        task_context.context_arrived.has_arrived(),
        "r2's report wakes the lead's other calls"
    );
    let tool = WaitForAgentsTool::new(ctx.clone(), "lead".into(), Arc::new(server.client()));
    let for_r1 = HashMap::from([
        ("runs".to_string(), json!("r1")),
        ("timeout_seconds".to_string(), json!(1)),
    ]);
    let result = within(tool.execute(&task_context, for_r1.clone()))
        .await
        .unwrap();
    assert!(result.starts_with("Nothing new in 1 s."), "{result}");

    let (result, ()) = within(async {
        tokio::join!(tool.execute(&task_context, for_r1), async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            workflow
                .post_note(crate::notes::Note::new("Look at r2.").to(["lead"]))
                .unwrap();
        })
    })
    .await;
    assert!(result.unwrap().starts_with(board::NOTE_ARRIVED));
    let pending = workflow.pending_news(lead);
    assert!(
        pending.iter().any(|item| item.body.contains("r2 found it")),
        "{pending:?}"
    );
}

/// `wait_for_agents` takes its time from the call's prompt cache, as
/// `wait_for_message` does. It waits as long as the cache's deadline
/// leaves, however the request that made the call was timed, and not at all
/// once none is left or the request's anchor isn't known.
#[tokio::test]
async fn a_wait_for_agents_stays_inside_the_cache() {
    // r1 works until the server is dropped.
    let server = ResponsesServer::start(|_, _| None).await;
    let workspace = Workspace::new();
    let workflow = builder(&server, &workspace, SubagentsConfig::default())
        .build()
        .unwrap();
    let ctx = workflow.context();
    let lead = uuid::Uuid::new_v4();
    ctx.subagents
        .start(
            ctx,
            lead,
            "lead",
            0,
            &workspace.0,
            "worker",
            "Search slowly.",
            None,
            false,
            None,
            None,
            std::collections::BTreeMap::new(),
        )
        .await
        .unwrap();
    let tool = WaitForAgentsTool::new(ctx.clone(), "lead".into(), Arc::new(server.client()));
    let five_minutes = arko_ai::PromptCacheLifetime::Known(Duration::from_secs(300));
    let anchored = |ago: u64| {
        arko_agents::PromptCacheWindow::new(
            five_minutes,
            tokio::time::Instant::now().checked_sub(Duration::from_secs(ago)),
        )
    };
    let missing = arko_agents::PromptCacheWindow::new(five_minutes, None);
    // 270 seconds less 268 leaves 2. Less 290 or no anchor leaves nothing.
    for (window, said, at_least, below) in [
        (anchored(268), "Nothing new in 2 s.", 1.8, 10.0),
        (anchored(290), "Nothing new in 0 s.", 0.0, 0.5),
        (missing, "Nothing new in 0 s.", 0.0, 0.5),
    ] {
        let mut task_context = TaskContext::new(lead, "lead", "", &workspace.0);
        task_context.prompt_cache = window;
        let started = std::time::Instant::now();
        let result = tool
            .execute(
                &task_context,
                HashMap::from([("runs".to_string(), json!("r1"))]),
            )
            .await
            .unwrap();
        let waited = started.elapsed().as_secs_f64();
        assert!(result.starts_with(said), "{result}");
        assert!((at_least..below).contains(&waited), "{said}: {waited}");
    }
}

/// The board's wait ends `timeout` after the call began, not after the
/// board looked at it. Time that went before, such as the checks and locks of
/// the call, comes out of the wait, and a call whose time is up waits no time.
#[tokio::test]
async fn the_board_s_wait_ends_at_the_deadline_of_the_calls_start() {
    // r1 works until the server is dropped.
    let server = ResponsesServer::start(|_, _| None).await;
    let workspace = Workspace::new();
    let workflow = builder(&server, &workspace, SubagentsConfig::default())
        .build()
        .unwrap();
    let ctx = workflow.context();
    let lead = uuid::Uuid::new_v4();
    ctx.subagents
        .start(
            ctx,
            lead,
            "lead",
            0,
            &workspace.0,
            "worker",
            "Search slowly.",
            None,
            false,
            None,
            None,
            std::collections::BTreeMap::new(),
        )
        .await
        .unwrap();
    let (stop, moved, arrived) = (
        arko_agents::stop::StopSignal::never(),
        arko_agents::MoveSignal::never(),
        arko_agents::ContextSignal::never(),
    );
    let signals = board::WaitSignals {
        stop: &stop,
        moved: &moved,
        context_arrived: &arrived,
        claude_code: false,
    };
    // (how long ago the call began, the wait it asked for, how long this
    // takes in seconds at most, and at least)
    for (began, wait, at_least, below) in [
        (Duration::ZERO, 1, 0.9, 5.0),
        (Duration::from_millis(1500), 2, 0.4, 1.4),
        (Duration::from_secs(2), 2, 0.0, 0.5),
        (Duration::from_secs(30), 2, 0.0, 0.5),
    ] {
        let started = tokio::time::Instant::now().checked_sub(began).unwrap();
        let entered = std::time::Instant::now();
        let result = ctx
            .subagents
            .wait(
                ctx,
                lead,
                "lead",
                Some(vec!["r1".to_string()]),
                false,
                started,
                Duration::from_secs(wait),
                &signals,
            )
            .await
            .unwrap();
        let waited = entered.elapsed().as_secs_f64();
        assert!(
            result.starts_with(&format!("Nothing new in {wait} s.")),
            "{result}"
        );
        assert!(
            (at_least..below).contains(&waited),
            "began {began:?} ago, asked {wait} s, waited {waited}"
        );
    }
}

/// A stop_agent call dropped once the provider was asked leaves the run
/// closed.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_dropped_while_the_provider_removes_leaves_the_run_closed() {
    let workspace = Workspace::new();
    let provider = Arc::new(HeldFolders {
        root: workspace.0.join("isolated"),
        ..HeldFolders::default()
    });
    let (workflow, _server) = finished_isolated_run(&workspace, provider.clone(), None).await;
    let ctx = workflow.context().clone();
    let run = workflow.subagents()[0].clone();
    let previous = workflow.agent_result(run.run_id).unwrap();
    let removal = tokio::spawn({
        let ctx = ctx.clone();
        let lead = run.caller_run_id;
        async move { ctx.subagents.stop(&ctx, lead, "r1", "", true).await }
    });
    within(provider.removing.notified()).await;
    removal.abort();
    assert!(removal.await.unwrap_err().is_cancelled());
    provider.go_on.notify_one();
    assert_eq!(workflow.subagents()[0].state, SubagentState::Closed);
    let continued = within(workflow.continue_agent(&previous, "More.")).await;
    assert!(continued.is_err(), "a run being removed was continued");
}

/// Combining `workspace` and `isolated: true` resolves `workspace` (still
/// enforcing workspace boundaries) and passes it as `WorkspaceRequest::base`
/// so the provider isolates from that directory.
#[tokio::test]
async fn workspace_and_isolated_creates_worktree_from_resolved_workspace() {
    let workspace = Workspace::new();
    let repo = workspace.0.join("nested-repo");
    std::fs::create_dir_all(&repo).unwrap();
    let run_git = |args: &[&str]| {
        let output = std::process::Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    run_git(&["init", "-q"]);
    std::fs::write(repo.join("hello.txt"), "hi").unwrap();
    run_git(&["add", "."]);
    run_git(&[
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@t",
        "commit",
        "-q",
        "-m",
        "init",
    ]);

    let server = serve(vec![
        (
            "lead",
            vec![
                (
                    "start_agent",
                    json!({
                        "agent": "worker",
                        "task": "Check nested repo.",
                        "workspace": "nested-repo",
                        "isolated": true,
                    }),
                ),
                wait(),
                (
                    "start_agent",
                    json!({
                        "agent": "worker",
                        "task": "Escape.",
                        "workspace": "..",
                        "isolated": true,
                    }),
                ),
            ],
        ),
        ("r1", vec![("where", json!({}))]),
    ])
    .await;

    let provider = Arc::new(GitWorktreeProvider::new(workspace.0.join("worktrees")));
    let config = SubagentsConfig::default().workspace_provider(provider);
    let workflow = builder(&server, &workspace, config).build().unwrap();
    within(workflow.run_agent("lead", "Delegate."))
        .await
        .unwrap();

    let runs = workflow.subagents();
    assert_eq!(runs.len(), 1);
    let isolated = runs[0].isolated.as_ref().expect("isolated workspace");
    assert_eq!(
        std::fs::canonicalize(isolated.repository.as_ref().unwrap()).unwrap(),
        std::fs::canonicalize(&repo).unwrap()
    );
    assert!(runs[0].workspace.join("hello.txt").is_file());

    // An isolated workspace still has to be inside the working directory.
    let lead = bodies_of(&server, "lead");
    assert!(
        result_of(&lead[3], "lead", 2).contains("must be inside your working directory"),
        "{}",
        result_of(&lead[3], "lead", 2)
    );
}

/// Host parameters added via `SubagentsConfig::message_parameter` appear on
/// `message_agent`'s tool definition and JSON schema.
#[tokio::test]
async fn message_parameters_appear_on_message_agent_definition() {
    let workspace = Workspace::new();
    let server = serve(vec![("lead", vec![])]).await;
    let config =
        SubagentsConfig::default().message_parameter(arko_agents::ToolParameterDefinition {
            name: "confirm_uncached".to_string(),
            description: "Continue a finished run even when its cache expired.".to_string(),
            param_type: arko_agents::ToolParameterType::Bool,
            required: false,
            is_path: false,
            flag: None,
            default_value: None,
            enum_values: None,
        });
    let workflow = builder(&server, &workspace, config).build().unwrap();
    let tool = super::MessageAgentTool::new(workflow.context().clone(), true);
    let def = arko_agents::Tool::definition(&tool);
    let schema = def.to_json_schema();
    assert_eq!(schema["properties"]["confirm_uncached"]["type"], "boolean");
    assert!(
        def.parameters
            .iter()
            .any(|p| p.name == "confirm_uncached" && !p.required)
    );
}

/// The wait tools tell agents that an idle wait ends before the prompt cache
/// expires. A shorter timeout is for acting sooner. That guidance should keep
/// the agent waiting with the tools instead of ending its turn or getting
/// "Nothing new" after a short timeout.
#[tokio::test]
async fn the_wait_tools_say_a_wait_ends_before_the_cache_lapses() {
    let workspace = Workspace::new();
    let server = serve(vec![("lead", vec![])]).await;
    let workflow = builder(&server, &workspace, SubagentsConfig::default())
        .build()
        .unwrap();
    let ctx = workflow.context();
    let agents = WaitForAgentsTool::new(ctx.clone(), "lead".into(), Arc::new(server.client()));
    let def = Tool::definition(&agents);
    assert!(
        def.description
            .contains("returns shortly before your prompt cache lapses, so call it again"),
        "{}",
        def.description
    );
    assert!(def.description.contains("other context such as a note"));
    assert!(
        !def.description.contains("can't go on"),
        "{}",
        def.description
    );
    let message = crate::messaging::wait::WaitForMessageTool::new(
        ctx.clone(),
        "lead".into(),
        Arc::new(server.client()),
    );
    for def in [def, Tool::definition(&message)] {
        let timeout = def
            .parameters
            .iter()
            .find(|p| p.name == "timeout_seconds")
            .unwrap();
        assert_eq!(
            timeout.description,
            "Optional: a shorter limit in seconds, for when you must act sooner.",
            "{}",
            def.name
        );
    }
}

/// A note posted while a subagent waits for its lead to answer `ask_user`
/// ends the wait promptly, and the subagent reads the note in its next
/// request without waiting for the question timeout.
#[tokio::test]
async fn a_note_ends_a_subagents_question_wait() {
    let server = ResponsesServer::start(|_, body| {
        if role(body) == "r1" {
            let turn = body.matches("\"function_call_output\"").count();
            return Some(match turn {
                0 => tool_call_turn(
                    "q0",
                    "ask_user",
                    json!({ "questions": "May I delete the cache?" }),
                ),
                _ => complete_turn("done", "read the note"),
            });
        }
        None
    })
    .await;
    let workspace = Workspace::new();
    let mut worker = agent_config("Worker");
    worker
        .tool_config
        .available_tool_names
        .push("ask_user".to_string());
    let workflow = builder_with(&server, &workspace, SubagentsConfig::default(), worker)
        .build()
        .unwrap();
    let ctx = workflow.context();
    let lead = uuid::Uuid::new_v4();
    ctx.subagents
        .start(
            ctx,
            lead,
            "lead",
            0,
            &workspace.0,
            "worker",
            "Check the cache.",
            None,
            false,
            None,
            None,
            std::collections::BTreeMap::new(),
        )
        .await
        .unwrap();
    until(|| workflow.subagents().iter().any(|run| run.asking)).await;
    let run_id = workflow.subagents()[0].run_id;
    workflow
        .post_note(crate::notes::Note::new("Keep the cache.").for_run(run_id))
        .unwrap();
    until(|| {
        workflow
            .subagents()
            .iter()
            .all(|run| run.state == SubagentState::Finished)
    })
    .await;
    let worker_bodies = bodies_of(&server, "r1");
    let last = worker_bodies.last().unwrap();
    assert!(
        last.contains("A note for you arrived while you waited for your lead's answer"),
        "{last}"
    );
    assert!(last.contains("Keep the cache."), "{last}");
}

/// A direct host message sent while a subagent waits for its lead to answer
/// `ask_user` ends the wait promptly, and the subagent reads the message in
/// its next request.
#[tokio::test]
async fn a_host_message_ends_a_subagents_question_wait() {
    let server = ResponsesServer::start(|_, body| {
        if role(body) == "r1" {
            let turn = body.matches("\"function_call_output\"").count();
            return Some(match turn {
                0 => tool_call_turn(
                    "q0",
                    "ask_user",
                    json!({ "questions": "May I delete the cache?" }),
                ),
                _ => complete_turn("done", "read the host message"),
            });
        }
        None
    })
    .await;
    let workspace = Workspace::new();
    let mut worker = agent_config("Worker");
    worker
        .tool_config
        .available_tool_names
        .push("ask_user".to_string());
    let workflow = builder_with(&server, &workspace, SubagentsConfig::default(), worker)
        .build()
        .unwrap();
    let ctx = workflow.context();
    let lead = uuid::Uuid::new_v4();
    ctx.subagents
        .start(
            ctx,
            lead,
            "lead",
            0,
            &workspace.0,
            "worker",
            "Check the cache.",
            None,
            false,
            None,
            None,
            std::collections::BTreeMap::new(),
        )
        .await
        .unwrap();
    until(|| workflow.subagents().iter().any(|run| run.asking)).await;
    let run_id = workflow.subagents()[0].run_id;
    ctx.subagents.host_mail(
        ctx,
        run_id,
        "worker",
        "The user sent you a message directly:".into(),
        "Leave the cache alone.".into(),
    );
    until(|| {
        workflow
            .subagents()
            .iter()
            .all(|run| run.state == SubagentState::Finished)
    })
    .await;
    let worker_bodies = bodies_of(&server, "r1");
    let last = worker_bodies.last().unwrap();
    assert!(
        last.contains("An update for you arrived while you waited for your lead's answer"),
        "{last}"
    );
    assert!(last.contains("Leave the cache alone."), "{last}");
}

/// Cancelling a workflow while `SubagentHook::prepare_start` waits fires
/// `StartCall::stop` so the hook winds down instead of hanging.
#[tokio::test]
async fn a_stop_fires_the_start_hook_stop_signal() {
    struct StopHook {
        waiting: tokio::sync::watch::Sender<bool>,
        saw_stop: std::sync::atomic::AtomicBool,
    }

    #[async_trait::async_trait]
    impl SubagentHook for StopHook {
        fn prepare(&self, _: &StartRequest, _: &mut AgentConfig) -> Result<(), String> {
            Ok(())
        }

        async fn prepare_start(
            &self,
            _: &StartRequest,
            _: &mut AgentConfig,
            call: &StartCall,
        ) -> Result<StartOutcome, String> {
            let _ = self.waiting.send(true);
            call.stop.stopping().await;
            self.saw_stop
                .store(true, std::sync::atomic::Ordering::SeqCst);
            Ok(StartOutcome::NotStarted("stopped".into()))
        }
    }

    let server = serve(vec![("lead", vec![start("Never starts.")])]).await;
    let workspace = Workspace::new();
    let (waiting_tx, mut waiting_rx) = tokio::sync::watch::channel(false);
    let hook = Arc::new(StopHook {
        waiting: waiting_tx,
        saw_stop: std::sync::atomic::AtomicBool::new(false),
    });
    let workflow = Arc::new(
        builder(
            &server,
            &workspace,
            SubagentsConfig::default().hook(hook.clone()),
        )
        .build()
        .unwrap(),
    );
    let run = tokio::spawn({
        let workflow = workflow.clone();
        async move { workflow.run_agent("lead", "Start worker.").await }
    });
    within(waiting_rx.wait_for(|waiting| *waiting))
        .await
        .unwrap();
    workflow.cancel();
    let outcome = within(run).await.unwrap();
    assert!(outcome.is_err(), "{outcome:?}");
    assert!(
        hook.saw_stop.load(std::sync::atomic::Ordering::SeqCst) || workflow.subagents().is_empty()
    );
}
