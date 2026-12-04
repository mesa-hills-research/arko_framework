//! A report asked of a run alone (`Workflow::request_report`), without a
//! handover.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use super::*;
use crate::persistence::PersistenceConfig;
use crate::policy::AgentPause;
use crate::test_support::{
    ProbeTool, Reply, ResponsesServer, Workspace, agent_config, complete_turn, text_turn,
    tool_call_turn,
};
use crate::workflow::stop::{RunStopIntent, StopRequest};

/// How the default request for a report alone begins.
const REQUESTED: &str = "Write a report of your work so far now.";

/// An agent offered the probe, whose reply in text ends its task, and which
/// gives a report with `handover_report`.
fn agent() -> AgentConfig {
    let mut config = agent_config("Main");
    config.tool_config.available_tool_names = vec!["probe".into()];
    config.tool_config.text_reply_ends_task = true;
    config.handover = Some(arko_agents::HandoverConfig::at_input_tokens(1_000_000));
    config
}

fn builder(
    server: &ResponsesServer,
    workspace: &Workspace,
    config: AgentConfig,
) -> WorkflowBuilder {
    Workflow::builder()
        .name("report-test")
        .workspace(&workspace.0)
        .llm_client(Arc::new(server.client()))
        .agent("main", config)
        .persistence(PersistenceConfig::new(workspace.0.join(".run")))
}

fn bodies(server: &ResponsesServer) -> Vec<Value> {
    server
        .bodies()
        .iter()
        .map(|body| serde_json::from_str(body).unwrap())
        .collect()
}

/// The report call that answers a request for a report.
fn report_turn() -> String {
    tool_call_turn(
        "report",
        "handover_report",
        json!({"report": "REPORT: said hello."}),
    )
}

/// The run writes the report in one more turn of its conversation, with
/// the same prompt cache key, and completes with it as its summary. No
/// fresh conversation starts, and the conversation goes on after it.
#[tokio::test]
async fn a_report_is_written_on_request_in_the_same_conversation() {
    let workspace = Workspace::new();
    let server = ResponsesServer::start(|index, body| {
        Some(if body.contains(REQUESTED) && !body.contains("Go on.") {
            report_turn()
        } else {
            text_turn(&format!("t{index}"), "Sure.")
        })
    })
    .await;
    let workflow = builder(&server, &workspace, agent())
        .agent_tool("main", ProbeTool::new("probe", false))
        .build()
        .unwrap();
    let first = workflow.run_agent("main", "Hello.").await.unwrap();
    let asked = chrono::Utc::now();
    let result = workflow.request_report(&first, None).await.unwrap();
    assert_eq!(result.agent_run_id, first.agent_run_id);
    // The report's request is the run's latest now.
    let sent = |result: &AgentResult| result.info().latest_request.latest().unwrap().sent_at;
    assert!(sent(&first) < asked && asked <= sent(&result));
    assert_eq!(
        result.info().latest_request,
        result.task().unwrap().latest_request
    );
    assert_eq!(result.status, AgentRunStatus::Completed);
    assert_eq!(result.summary, "REPORT: said hello.");
    let task = result.task().unwrap();
    assert!(task.handovers.is_empty());
    assert!(task.handover_requested.is_none());
    let sent = bodies(&server);
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0]["prompt_cache_key"], sent[1]["prompt_cache_key"]);
    let input = sent[1]["input"].to_string();
    assert!(input.contains("Hello.") && input.contains("Sure.") && input.contains(REQUESTED));
    assert_eq!(
        workflow.agent_result(first.agent_run_id).unwrap().summary,
        result.summary
    );

    workflow.continue_agent(&result, "Go on.").await.unwrap();
    let last = bodies(&server).pop().unwrap()["input"].to_string();
    assert!(last.contains("REPORT: said hello.") && last.contains("Go on."));
}

/// The host's request replaces the default, and the run's other calls,
/// `complete_task` included, are rejected until the report comes.
#[tokio::test]
async fn a_report_s_request_is_the_host_s_and_other_calls_wait() {
    let workspace = Workspace::new();
    let server = ResponsesServer::start(|_, body| {
        Some(if !body.contains("Summarize it for the next model.") {
            complete_turn("c0", "Started.")
        } else if !body.contains("call_p1") {
            tool_call_turn("p1", "probe", json!({}))
        } else if !body.contains("call_c1") {
            complete_turn("c1", "Done.")
        } else {
            report_turn()
        })
    })
    .await;
    let mut config = agent();
    config.tool_config.text_reply_ends_task = false;
    let probe = ProbeTool::new("probe", false);
    let workflow = builder(&server, &workspace, config)
        .agent_tool("main", probe.clone())
        .build()
        .unwrap();
    let first = workflow.run_agent("main", "Hello.").await.unwrap();
    assert_eq!(first.summary, "Started.");
    let result = workflow
        .request_report(&first, Some("Summarize it for the next model."))
        .await
        .unwrap();
    assert_eq!(result.summary, "REPORT: said hello.");
    assert_eq!(probe.calls(), 0);
    let input = bodies(&server).pop().unwrap()["input"].to_string();
    assert!(!input.contains(REQUESTED), "{input}");
    let rejected =
        "This call was not run: your handover report is due. Call handover_report with the report.";
    assert_eq!(input.matches(rejected).count(), 2, "{input}");
}

/// An error at the report's request. The error policy's automatic recovery
/// doesn't apply. The caller gets the pause with its cause and kind, and the
/// run is as it was before the request, its model calls still counted.
async fn a_failed_report(
    reply: Reply,
    config: AgentConfig,
) -> (
    WorkflowError,
    AgentResult,
    AgentResult,
    Workflow,
    ResponsesServer,
    Workspace,
) {
    let workspace = Workspace::new();
    let reply = Arc::new(parking_lot::Mutex::new(Some(reply)));
    let server = ResponsesServer::start_async(move |index, body| {
        let reply = if body.contains(REQUESTED) {
            reply.lock().take()
        } else {
            None
        };
        let reply =
            reply.unwrap_or_else(|| Reply::Stream(text_turn(&format!("t{index}"), "Sure.")));
        Box::pin(async move { Some(reply) })
    })
    .await;
    let workflow = builder(&server, &workspace, config)
        .agent_tool("main", ProbeTool::new("probe", false))
        .build()
        .unwrap();
    let first = workflow.run_agent("main", "Hello.").await.unwrap();
    let error = tokio::time::timeout(
        Duration::from_secs(20),
        workflow.request_report(&first, None),
    )
    .await
    .expect("the report doesn't wait")
    .unwrap_err();
    let restored = workflow.agent_result(first.agent_run_id).unwrap();
    (error, first, restored, workflow, server, workspace)
}

/// A credential the provider refuses.
#[tokio::test]
async fn a_report_refused_for_its_credential_says_so_and_leaves_the_run_as_it_was() {
    let (error, first, restored, workflow, server, _workspace) = a_failed_report(
        Reply::Status {
            status: 401,
            retry_after: None,
            body: json!({"error": {"message": "Incorrect API key provided.", "type": "invalid_request_error", "code": "invalid_api_key"}}).to_string(),
        },
        agent(),
    )
    .await;
    assert!(
        matches!(
            &error,
            WorkflowError::AgentPaused {
                pause: AgentPause::ErrorRecovery {
                    error_kind: Some(arko_ai::ErrorKind::Authentication),
                    ..
                },
                ..
            }
        ),
        "{error}"
    );
    assert_eq!(restored.status, AgentRunStatus::Completed);
    assert_eq!(restored.summary, first.summary);
    let (before, after) = (first.task().unwrap(), restored.task().unwrap());
    assert_eq!(
        after.conversation.messages.len(),
        before.conversation.messages.len()
    );
    assert!(after.handover_requested.is_none());
    assert!(after.usage_history.len() >= before.usage_history.len());
    // The run goes on from where it was.
    workflow.continue_agent(&restored, "Go on.").await.unwrap();
    let last = bodies(&server).pop().unwrap()["input"].to_string();
    assert!(!last.contains(REQUESTED), "{last}");
}

/// A plan's usage limit isn't waited out, also by an agent set to wait
/// until it resets.
#[tokio::test]
async fn a_report_at_a_plan_limit_doesn_t_wait_for_the_reset() {
    let mut config = agent();
    config.llm_retry_config.usage_limit_policy = arko_agents::UsageLimitPolicy::WaitUntilReset {
        max_wait_ms: 3_600_000,
    };
    let resets_at = chrono::Utc::now().timestamp() + 60;
    let (error, _, restored, _, _, _workspace) = a_failed_report(
        Reply::Status {
            status: 429,
            retry_after: Some(60),
            body: json!({"error": {"type": "usage_limit_reached", "message": "The usage limit has been reached", "plan_type": "pro", "resets_at": resets_at}}).to_string(),
        },
        config,
    )
    .await;
    assert!(
        matches!(
            &error,
            WorkflowError::AgentPaused {
                pause: AgentPause::ErrorRecovery {
                    cause: arko_agents::ErrorRecoveryCause::UsageLimit { .. },
                    ..
                },
                ..
            }
        ),
        "{error}"
    );
    assert_eq!(restored.status, AgentRunStatus::Completed);
}

/// Stopping the run cancels the report. The caller gets the stop, and the
/// run is as it was before the request.
#[tokio::test]
async fn a_report_is_cancelled_by_stopping_the_run() {
    let workspace = Workspace::new();
    let server = ResponsesServer::start(|index, body| {
        // The report's request waits until the run is stopped.
        (!body.contains(REQUESTED) || body.contains("Go on."))
            .then(|| text_turn(&format!("t{index}"), "Sure."))
    })
    .await;
    let workflow = Arc::new(
        builder(&server, &workspace, agent())
            .agent_tool("main", ProbeTool::new("probe", false))
            .build()
            .unwrap(),
    );
    let first = workflow.run_agent("main", "Hello.").await.unwrap();
    let report = tokio::spawn({
        let (workflow, first) = (workflow.clone(), first.clone());
        async move { workflow.request_report(&first, None).await }
    });
    server.wait_for_requests(2).await;
    assert!(workflow.stop_run(
        first.agent_run_id,
        StopRequest::new(crate::workflow::stop::StopKind::Operator, "Ctrl-C"),
        RunStopIntent::Relaunch,
    ));
    let error = tokio::time::timeout(Duration::from_secs(20), report)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert!(
        matches!(error, WorkflowError::AgentStopped { .. }),
        "{error}"
    );
    let restored = workflow.agent_result(first.agent_run_id).unwrap();
    assert_eq!(restored.status, AgentRunStatus::Completed);
    assert!(restored.stopped_by.is_none());
    assert_eq!(
        restored.task().unwrap().conversation.messages.len(),
        first.task().unwrap().conversation.messages.len()
    );
    workflow.continue_agent(&restored, "Go on.").await.unwrap();
}

/// A Claude Code agent writes the report in a copy of its session, as a
/// reply, also when it compacts in Claude Code, and no fresh session starts.
#[tokio::test]
async fn a_claude_code_agent_writes_a_report_on_request_in_its_session() {
    use super::recovery_tests::FakeClaude;
    let fake = FakeClaude::new(json!([
        [{"tool": "mcp__arko__complete_task", "input": {"summary": "Started."}}],
        [{"text": "REPORT: started the work."}],
    ]));
    let workspace = Workspace::new();
    let server =
        ResponsesServer::start(|index, _| Some(text_turn(&format!("t{index}"), "Sure."))).await;
    let mut claude = fake.agent();
    claude.handover = Some(arko_agents::HandoverConfig {
        compact_in_claude_code: true,
        ..arko_agents::HandoverConfig::at_input_tokens(1)
    });
    let workflow = builder(&server, &workspace, claude).build().unwrap();
    let first = workflow.run_agent("main", "Start.").await.unwrap();
    let session = first.task().unwrap().claude_code_session.clone().unwrap();
    let result = workflow.request_report(&first, None).await.unwrap();
    assert_eq!(result.summary, "REPORT: started the work.");
    let task = result.task().unwrap();
    assert!(task.handovers.is_empty());
    // Written in a copy of the session, which the run goes on in.
    assert_ne!(task.claude_code_session.as_deref(), Some(session.as_str()));
    let users = fake.logged("user");
    assert_eq!(users.len(), 2, "{users:?}");
    let input = users[1]["text"].as_str().unwrap();
    assert!(input.contains("Reply with it as plain text"), "{input}");
    assert!(!input.starts_with("/compact"), "{input}");
}

/// How a report ends that doesn't come.
#[derive(Clone, Copy, Debug)]
enum NoReport {
    /// Its request fails.
    Failed,
    /// The host stops the run.
    Stopped,
}

/// A peer's message that reaches the run while it writes a report that
/// doesn't come is held back, as during any report, and is given once when
/// the run goes on, in the same workflow, or after a resume from a
/// checkpoint.
#[tokio::test]
async fn a_message_during_a_report_that_doesn_t_come_is_given_once() {
    for (end, reload) in [
        (NoReport::Failed, false),
        (NoReport::Failed, true),
        (NoReport::Stopped, false),
        (NoReport::Stopped, true),
    ] {
        let workspace = Workspace::new();
        let release = Arc::new(tokio::sync::Notify::new());
        let server = {
            let release = release.clone();
            ResponsesServer::start_async(move |index, body| {
                let release = release.clone();
                Box::pin(async move {
                    if body.contains(REQUESTED) && !body.contains("Go on.") {
                        // Held until the message is in, then failed (or
                        // held for good, for a stop).
                        release.notified().await;
                        return matches!(end, NoReport::Failed).then(|| Reply::Status {
                            status: 401,
                            retry_after: None,
                            body: json!({"error": {"message": "Incorrect API key provided.", "type": "invalid_request_error", "code": "invalid_api_key"}}).to_string(),
                        });
                    }
                    Some(Reply::Stream(text_turn(&format!("t{index}"), "Sure.")))
                })
            })
            .await
        };
        let build = || {
            builder(&server, &workspace, agent())
                .agent("peer", agent_config("Peer"))
                .agent_tool("main", ProbeTool::new("probe", false))
        };
        let workflow = Arc::new(build().build().unwrap());
        let first = workflow.run_agent("main", "Hello.").await.unwrap();
        let report = tokio::spawn({
            let (workflow, first) = (workflow.clone(), first.clone());
            async move { workflow.request_report(&first, None).await }
        });
        server.wait_for_requests(2).await;
        workflow
            .context()
            .messages
            .send("peer", None, "main", "Use British spelling.".into(), vec![])
            .await
            .unwrap();
        // Taken by the run, which holds it back while the report is due.
        tokio::time::sleep(Duration::from_millis(300)).await;
        match end {
            NoReport::Failed => release.notify_one(),
            NoReport::Stopped => {
                assert!(workflow.stop_run(
                    first.agent_run_id,
                    StopRequest::new(crate::workflow::stop::StopKind::Operator, "Ctrl-C"),
                    RunStopIntent::Relaunch,
                ));
            }
        }
        tokio::time::timeout(Duration::from_secs(20), report)
            .await
            .unwrap()
            .unwrap()
            .unwrap_err();
        let workflow = if reload {
            workflow.checkpoint().await.unwrap();
            drop(workflow);
            Arc::new(
                build()
                    .resume_from(latest_checkpoint(&workspace))
                    .build()
                    .unwrap(),
            )
        } else {
            workflow
        };
        let restored = workflow.agent_result(first.agent_run_id).unwrap();
        workflow.continue_agent(&restored, "Go on.").await.unwrap();
        let input = bodies(&server).pop().unwrap()["input"].to_string();
        assert_eq!(
            input.matches("Use British spelling.").count(),
            1,
            "{end:?}, reload {reload}: {input}"
        );
    }
}

/// The latest checkpoint of the run directory.
fn latest_checkpoint(workspace: &Workspace) -> std::path::PathBuf {
    let run = workspace.0.join(".run");
    let name = std::fs::read_to_string(run.join("latest-checkpoint")).unwrap();
    run.join(name.trim())
}

/// Under the error policies that inform the agent too, a report's plan
/// limit and refused credential come back as the pause that says why, with
/// the agent set to wait for a plan's reset.
#[tokio::test]
async fn a_report_s_failure_says_why_under_every_error_policy() {
    for policy in [
        arko_agents::LLMErrorPolicy::InformAgentAndContinue,
        arko_agents::LLMErrorPolicy::RetryThenInformAgent { max_attempts: 2 },
    ] {
        let mut config = agent();
        config.llm_error_policy = policy.clone();
        config.llm_retry_config.usage_limit_policy =
            arko_agents::UsageLimitPolicy::WaitUntilReset {
                max_wait_ms: 3_600_000,
            };
        let (error, ..) = a_failed_report(
            Reply::Status {
                status: 401,
                retry_after: None,
                body: json!({"error": {"message": "Incorrect API key provided.", "type": "invalid_request_error", "code": "invalid_api_key"}}).to_string(),
            },
            config.clone(),
        )
        .await;
        assert!(
            matches!(
                &error,
                WorkflowError::AgentPaused {
                    pause: AgentPause::ErrorRecovery {
                        error_kind: Some(arko_ai::ErrorKind::Authentication),
                        ..
                    },
                    ..
                }
            ),
            "{policy:?}: {error}"
        );
        let resets_at = chrono::Utc::now().timestamp() + 60;
        let (error, ..) = a_failed_report(
            Reply::Status {
                status: 429,
                retry_after: Some(60),
                body: json!({"error": {"type": "usage_limit_reached", "message": "The usage limit has been reached", "plan_type": "pro", "resets_at": resets_at}}).to_string(),
            },
            config,
        )
        .await;
        assert!(
            matches!(
                &error,
                WorkflowError::AgentPaused {
                    pause: AgentPause::ErrorRecovery {
                        cause: arko_agents::ErrorRecoveryCause::UsageLimit { .. },
                        ..
                    },
                    ..
                }
            ),
            "{policy:?}: {error}"
        );
    }
}

/// The same for a Claude Code agent, a login Claude Code lacks, and a plan
/// limit it reports reached, under each error policy.
#[tokio::test]
async fn a_claude_code_report_s_failure_says_why_under_every_error_policy() {
    use super::recovery_tests::FakeClaude;
    let resets_at = chrono::Utc::now().timestamp() as u64 + 60;
    let failures = [
        json!([{"api_error": "authentication_failed", "text": "Not logged in · Please run /login", "status": null}]),
        json!([
            {"rate_limit": {"status": "rejected", "rateLimitType": "five_hour", "resetsAt": resets_at}},
            {"fail": "Claude usage limit reached."},
        ]),
    ];
    for policy in [
        arko_agents::LLMErrorPolicy::InformAgentAndContinue,
        arko_agents::LLMErrorPolicy::RetryThenInformAgent { max_attempts: 2 },
    ] {
        for (index, failure) in failures.iter().enumerate() {
            let fake = FakeClaude::new(json!([
                [{"tool": "mcp__arko__complete_task", "input": {"summary": "Started."}}],
                failure,
            ]));
            let workspace = Workspace::new();
            let server =
                ResponsesServer::start(|index, _| Some(text_turn(&format!("t{index}"), "Sure.")))
                    .await;
            let mut claude = fake.agent();
            claude.llm_error_policy = policy.clone();
            claude.llm_retry_config.usage_limit_policy =
                arko_agents::UsageLimitPolicy::WaitUntilReset {
                    max_wait_ms: 3_600_000,
                };
            let workflow = builder(&server, &workspace, claude).build().unwrap();
            let first = workflow.run_agent("main", "Start.").await.unwrap();
            let error = tokio::time::timeout(
                Duration::from_secs(20),
                workflow.request_report(&first, None),
            )
            .await
            .expect("the report doesn't wait")
            .unwrap_err();
            let WorkflowError::AgentPaused {
                pause:
                    AgentPause::ErrorRecovery {
                        cause, error_kind, ..
                    },
                ..
            } = &error
            else {
                panic!("{policy:?}: {error}");
            };
            if index == 0 {
                assert_eq!(*error_kind, Some(arko_ai::ErrorKind::Authentication));
            } else {
                assert!(
                    matches!(cause, arko_agents::ErrorRecoveryCause::UsageLimit { .. }),
                    "{cause:?}"
                );
            }
        }
    }
}

/// A Claude Code report that doesn't come leaves the session as it was,
/// since it was written in a copy. The run's next input goes on in the
/// session it had, which holds neither the request nor what the model wrote
/// of it. That holds for a session the runtime recorded no transcript entries
/// of too (saved by an older version, or compacted), which can't be cut back.
#[tokio::test]
async fn a_claude_code_report_that_doesn_t_come_leaves_the_session_as_it_was() {
    use super::recovery_tests::FakeClaude;
    for entries in [true, false] {
        let fake = FakeClaude::new(json!([
            [{"tool": "mcp__arko__complete_task", "input": {"summary": "Started."}}],
            [{"api_error": "authentication_failed", "text": "Not logged in · Please run /login", "status": null}],
            [{"tool": "mcp__arko__complete_task", "input": {"summary": "Went on."}}],
        ]));
        let workspace = Workspace::new();
        let server =
            ResponsesServer::start(|index, _| Some(text_turn(&format!("t{index}"), "Sure."))).await;
        let workflow = builder(&server, &workspace, fake.agent()).build().unwrap();
        let mut first = workflow.run_agent("main", "Start.").await.unwrap();
        let session = first.task().unwrap().claude_code_session.clone().unwrap();
        if !entries {
            let mut task = first.task().unwrap().clone();
            task.claude_code_entries.clear();
            first = AgentResult::of_task(first.agent_name.clone(), task);
        }
        workflow.request_report(&first, None).await.unwrap_err();
        let restored = workflow.agent_result(first.agent_run_id).unwrap();
        assert_eq!(
            restored.task().unwrap().claude_code_session.as_deref(),
            Some(session.as_str())
        );
        let result = workflow.continue_agent(&restored, "Go on.").await.unwrap();
        assert_eq!(result.summary, "Went on.");
        let users = fake.logged("user");
        assert_eq!(users.len(), 3, "{users:?}");
        let history = users[2]["history"].to_string();
        assert!(!history.contains("Write a report"), "{history}");
        assert!(!history.contains("Not logged in"), "{history}");
        assert!(history.contains("Start."), "{history}");
        let argv = fake.logged("argv")[2]["argv"].to_string();
        assert!(argv.contains(&format!("--resume={session}")), "{argv}");
        assert!(!argv.contains("--fork-session"), "{argv}");
    }
}

/// The agent of `agent()`, with the probe, in a workflow that keeps every
/// checkpoint it writes.
fn report_builder(server: &ResponsesServer, run_dir: &std::path::Path) -> WorkflowBuilder {
    Workflow::builder()
        .name("report-test")
        .workspace(run_dir.parent().unwrap())
        .llm_client(Arc::new(server.client()))
        .agent("main", agent())
        .agent_tool("main", ProbeTool::new("probe", false))
        .persistence(PersistenceConfig::new(run_dir).keep_last_checkpoints(100))
}

/// A server that answers every request with a plan's usage limit.
async fn limited_server() -> ResponsesServer {
    ResponsesServer::start_async(|_, _| {
        Box::pin(async move {
            Some(Reply::Status {
                status: 429,
                retry_after: Some(3600),
                body: json!({"error": {"type": "usage_limit_reached", "message": "The usage limit has been reached", "plan_type": "pro", "resets_at": chrono::Utc::now().timestamp() + 3600}}).to_string(),
            })
        })
    })
    .await
}

/// A refused credential, as the OpenAI API answers it.
fn refused() -> Reply {
    Reply::Status {
        status: 401,
        retry_after: None,
        body: json!({"error": {"message": "Incorrect API key provided.", "type": "invalid_request_error", "code": "invalid_api_key"}}).to_string(),
    }
}

/// Every checkpoint file of `run_dir`, the live one included.
fn checkpoint_files(run_dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(run_dir)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name().is_some_and(|name| {
                let name = name.to_string_lossy();
                (name.starts_with("checkpoint-") && name.ends_with(".json"))
                    || name == crate::persistence::LIVE_CHECKPOINT_FILE
            })
        })
        .collect()
}

/// A report run is never saved. Checkpoints taken during the report, and
/// the one its end writes, record the run as it was last saved, without
/// the report's request. A resume from one has nothing to resume or wait
/// for. No model is asked, though the resumed server answers every request
/// with a plan limit.
#[tokio::test]
async fn a_report_run_is_never_saved_in_a_checkpoint() {
    let workspace = Workspace::new();
    let run_dir = workspace.0.join(".run");
    let release = Arc::new(tokio::sync::Notify::new());
    let server = {
        let release = release.clone();
        ResponsesServer::start_async(move |index, body| {
            let release = release.clone();
            Box::pin(async move {
                if !body.contains(REQUESTED) {
                    return Some(Reply::Stream(text_turn(&format!("t{index}"), "Sure.")));
                }
                if !body.contains("function_call_output") {
                    return Some(Reply::Stream(tool_call_turn("p1", "probe", json!({}))));
                }
                // Held while the checkpoint is taken, then refused.
                release.notified().await;
                Some(refused())
            })
        })
        .await
    };
    let workflow = Arc::new(report_builder(&server, &run_dir).build().unwrap());
    let first = workflow.run_agent("main", "Hello.").await.unwrap();
    let report = tokio::spawn({
        let (workflow, first) = (workflow.clone(), first.clone());
        async move { workflow.request_report(&first, None).await }
    });
    server.wait_for_requests(3).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    workflow.checkpoint().await.unwrap();
    let during = latest_checkpoint(&workspace);
    release.notify_one();
    tokio::time::timeout(Duration::from_secs(20), report)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    drop(workflow);

    let files = checkpoint_files(&run_dir);
    assert!(files.len() >= 3, "{files:?}");
    for file in &files {
        let state = crate::persistence::PersistenceManager::load_checkpoint(file)
            .await
            .unwrap();
        let saved = state
            .agent_results_in(&run_dir)
            .unwrap()
            .into_iter()
            .find(|result| result.agent_run_id == first.agent_run_id)
            .unwrap();
        assert_eq!(
            saved.status,
            AgentRunStatus::Completed,
            "{}",
            file.display()
        );
        let task = saved.task().unwrap();
        assert!(task.handover_requested.is_none(), "{}", file.display());
        assert!(
            !serde_json::to_string(&task.conversation)
                .unwrap()
                .contains(REQUESTED),
            "{}",
            file.display()
        );
    }

    let limited = limited_server().await;
    for checkpoint in [during, latest_checkpoint(&workspace)] {
        let resumed = report_builder(&limited, &run_dir)
            .resume_from(&checkpoint)
            .build()
            .unwrap();
        assert!(resumed.interrupted_runs().is_empty());
        assert!(resumed.stopped_runs().is_empty());
        let restored = resumed.agent_result(first.agent_run_id).unwrap();
        assert_eq!(restored.status, AgentRunStatus::Completed);
        assert_eq!(restored.summary, first.summary);
    }
    assert_eq!(limited.requests(), 0);
}

/// A report call dropped while its run waits for the model (the workflow
/// kept) puts the run back as it was. The run goes on as usual, its
/// continuation is saved and resumes, and the error recovery policy applies
/// to it again.
#[tokio::test]
async fn a_dropped_report_call_leaves_the_run_to_go_on() {
    let workspace = Workspace::new();
    let run_dir = workspace.0.join(".run");
    let server = ResponsesServer::start_async(|index, body| {
        Box::pin(async move {
            if body.contains("Fail now.") {
                return Some(refused());
            }
            if body.contains(REQUESTED) && !body.contains("Go on.") {
                // The report waits for the model until the call is dropped.
                return None;
            }
            Some(Reply::Stream(text_turn(&format!("t{index}"), "Sure.")))
        })
    })
    .await;
    let workflow = Arc::new(report_builder(&server, &run_dir).build().unwrap());
    let first = workflow.run_agent("main", "Hello.").await.unwrap();
    let report = tokio::spawn({
        let (workflow, first) = (workflow.clone(), first.clone());
        async move { workflow.request_report(&first, None).await }
    });
    server.wait_for_requests(2).await;
    report.abort();
    let _ = report.await;
    let restored = workflow.agent_result(first.agent_run_id).unwrap();
    assert_eq!(restored.status, AgentRunStatus::Completed);
    assert_eq!(
        restored.task().unwrap().conversation.messages.len(),
        first.task().unwrap().conversation.messages.len()
    );
    let went_on = workflow.continue_agent(&restored, "Go on.").await.unwrap();
    let length = went_on.task().unwrap().conversation.messages.len();
    let input = bodies(&server).pop().unwrap()["input"].to_string();
    assert!(!input.contains(REQUESTED), "{input}");
    workflow.checkpoint().await.unwrap();

    let resumed = report_builder(&server, &run_dir)
        .resume_from(latest_checkpoint(&workspace))
        .build()
        .unwrap();
    let saved = resumed.agent_result(first.agent_run_id).unwrap();
    assert_eq!(saved.status, AgentRunStatus::Completed);
    assert_eq!(saved.task().unwrap().conversation.messages.len(), length);
    drop(resumed);

    let error = workflow
        .continue_agent(&went_on, "Fail now.")
        .await
        .unwrap_err();
    assert!(
        matches!(error, WorkflowError::AgentPaused {
        task_id,
        pause: crate::policy::AgentPause::ErrorRecovery { error_kind: Some(arko_ai::ErrorKind::Authentication), .. },
        ..
    } if task_id == first.agent_run_id),
        "{error}"
    );
}

/// A report asked of a result other than the recorded one (here, with a
/// note waiting), whose save then fails, the run put back as it was asked
/// of can't be saved, so checkpoints keep the state saved before, and a
/// resume has that state.
#[tokio::test]
async fn a_failed_save_after_a_report_keeps_the_state_saved_before() {
    let workspace = Workspace::new();
    let run_dir = workspace.0.join(".run");
    let server = ResponsesServer::start_async(|index, body| {
        Box::pin(async move {
            Some(if body.contains(REQUESTED) {
                refused()
            } else {
                Reply::Stream(text_turn(&format!("t{index}"), "Sure."))
            })
        })
    })
    .await;
    let workflow = report_builder(&server, &run_dir).build().unwrap();
    let first = workflow.run_agent("main", "Hello.").await.unwrap();
    let mut waiting = first.task().unwrap().clone();
    waiting.pending_context_injections = vec!["A held note: use tabs.".into()];
    let asked = AgentResult::of_task(first.agent_name.clone(), waiting);
    workflow
        .engine
        .persistence()
        .unwrap()
        .fail_task_writes
        .store(true, std::sync::atomic::Ordering::SeqCst);
    workflow.request_report(&asked, None).await.unwrap_err();
    // Put back as it was asked of, in memory.
    let restored = workflow.agent_result(first.agent_run_id).unwrap();
    assert_eq!(
        restored.task().unwrap().pending_context_injections,
        ["A held note: use tabs."]
    );
    workflow.checkpoint().await.unwrap();
    drop(workflow);

    let resumed = report_builder(&server, &run_dir)
        .resume_from(latest_checkpoint(&workspace))
        .build()
        .unwrap();
    let saved = resumed.agent_result(first.agent_run_id).unwrap();
    assert_eq!(saved.status, AgentRunStatus::Completed);
    let task = saved.task().unwrap();
    assert!(task.pending_context_injections.is_empty());
    assert!(task.handover_requested.is_none());
    assert_eq!(
        task.conversation.messages.len(),
        first.task().unwrap().conversation.messages.len()
    );
}

/// After a Claude Code report that came, the run goes on in the copy of its
/// session the report was written in, also after a resume from a checkpoint.
#[tokio::test]
async fn a_claude_code_run_goes_on_in_its_report_s_copy_after_a_resume() {
    use super::recovery_tests::FakeClaude;
    let fake = FakeClaude::new(json!([
        [{"tool": "mcp__arko__complete_task", "input": {"summary": "Started."}}],
        [{"text": "REPORT: started the work."}],
        [{"tool": "mcp__arko__complete_task", "input": {"summary": "Went on."}}],
    ]));
    let workspace = Workspace::new();
    let server =
        ResponsesServer::start(|index, _| Some(text_turn(&format!("t{index}"), "Sure."))).await;
    let workflow = builder(&server, &workspace, fake.agent()).build().unwrap();
    let first = workflow.run_agent("main", "Start.").await.unwrap();
    let session = first.task().unwrap().claude_code_session.clone().unwrap();
    let result = workflow.request_report(&first, None).await.unwrap();
    let copy = result.task().unwrap().claude_code_session.clone().unwrap();
    assert_ne!(copy, session);
    workflow.checkpoint().await.unwrap();
    drop(workflow);
    let resumed = builder(&server, &workspace, fake.agent())
        .resume_from(latest_checkpoint(&workspace))
        .build()
        .unwrap();
    let restored = resumed.agent_result(first.agent_run_id).unwrap();
    assert_eq!(
        restored.task().unwrap().claude_code_session.as_deref(),
        Some(copy.as_str())
    );
    let went_on = resumed.continue_agent(&restored, "Go on.").await.unwrap();
    assert_eq!(went_on.summary, "Went on.");
    let argv = fake.logged("argv")[2]["argv"].to_string();
    assert!(argv.contains(&format!("--resume={copy}")), "{argv}");
    assert!(!argv.contains("--fork-session"), "{argv}");
    let history = fake.logged("user")[2]["history"].to_string();
    assert!(history.contains("Write a report"), "{history}");
    assert!(history.contains("REPORT: started the work."), "{history}");
}

/// A server for the guard's edges, the agent's first run says "Sure.", and a
/// report request is answered as `report` says, by the number of results
/// the request carries.
async fn edge_server(
    report: impl Fn(usize) -> Option<Reply> + Send + Sync + 'static,
) -> ResponsesServer {
    let report = Arc::new(report);
    ResponsesServer::start_async(move |index, body| {
        let report = report.clone();
        Box::pin(async move {
            if body.contains(REQUESTED) && !body.contains("Go on.") {
                return report(body.matches("function_call_output").count());
            }
            Some(Reply::Stream(text_turn(&format!("t{index}"), "Sure.")))
        })
    })
    .await
}

/// A report that came is recorded by a task of its own. The caller
/// dropping the call while the run's result is being saved (the save held
/// up here) leaves the run recorded with its report all the same.
#[tokio::test]
async fn a_report_that_came_is_recorded_though_its_caller_drops_the_call() {
    let workspace = Workspace::new();
    let run_dir = workspace.0.join(".run");
    let server = edge_server(|_| Some(Reply::Stream(report_turn()))).await;
    let workflow = Arc::new(report_builder(&server, &run_dir).build().unwrap());
    let first = workflow.run_agent("main", "Hello.").await.unwrap();
    let hold = workflow.engine.persistence().unwrap().hold_writes().await;
    let report = tokio::spawn({
        let (workflow, first) = (workflow.clone(), first.clone());
        async move { workflow.request_report(&first, None).await }
    });
    server.wait_for_requests(2).await;
    // The report came, and its run's result is being saved.
    let came = tokio::time::timeout(Duration::from_secs(10), async {
        while !workflow.context().reports_in_flight.lock().is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    assert!(came.is_ok());
    report.abort();
    let _ = report.await;
    drop(hold);
    let recorded = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let result = workflow.agent_result(first.agent_run_id).unwrap();
            if result.summary == "REPORT: said hello." {
                return result;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the run is recorded with its report");
    assert_eq!(recorded.status, AgentRunStatus::Completed);
    workflow.checkpoint().await.unwrap();
    let resumed = report_builder(&server, &run_dir)
        .resume_from(latest_checkpoint(&workspace))
        .build()
        .unwrap();
    assert_eq!(
        resumed.agent_result(first.agent_run_id).unwrap().summary,
        "REPORT: said hello."
    );
}

/// A report run that never ends (it hangs and is aborted after one turn)
/// still gives the run put back the model calls and the context it took,
/// from the latest task its runtime reported, kept in memory alone.
#[tokio::test]
async fn a_report_run_aborted_after_a_turn_gives_back_what_it_took() {
    let workspace = Workspace::new();
    let run_dir = workspace.0.join(".run");
    let release = Arc::new(tokio::sync::Notify::new());
    let server = {
        let release = release.clone();
        ResponsesServer::start_async(move |index, body| {
            let release = release.clone();
            Box::pin(async move {
                if body.contains(REQUESTED) && !body.contains("Go on.") {
                    if body.contains("function_call_output") {
                        // The second request hangs until the call is dropped.
                        return None;
                    }
                    // The first waits for the peer's message, then calls.
                    release.notified().await;
                    return Some(Reply::Stream(tool_call_turn("p1", "probe", json!({}))));
                }
                Some(Reply::Stream(text_turn(&format!("t{index}"), "Sure.")))
            })
        })
        .await
    };
    let workflow = Arc::new(
        report_builder(&server, &run_dir)
            .agent("peer", agent_config("Peer"))
            .build()
            .unwrap(),
    );
    let first = workflow.run_agent("main", "Hello.").await.unwrap();
    let report = tokio::spawn({
        let (workflow, first) = (workflow.clone(), first.clone());
        async move { workflow.request_report(&first, None).await }
    });
    server.wait_for_requests(2).await;
    workflow
        .context()
        .messages
        .send("peer", None, "main", "Use British spelling.".into(), vec![])
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    release.notify_one();
    server.wait_for_requests(3).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    report.abort();
    let _ = report.await;

    let restored = workflow.agent_result(first.agent_run_id).unwrap();
    let (was, now) = (first.task().unwrap(), restored.task().unwrap());
    assert_eq!(
        now.conversation.messages.len(),
        was.conversation.messages.len()
    );
    assert_eq!(now.usage_history.len(), was.usage_history.len() + 1);
    // Its latest request is the one before the report's, as its conversation is.
    assert!(was.latest_request.latest().is_some());
    assert_eq!(now.latest_request, was.latest_request);
    assert!(
        now.pending_context_injections
            .iter()
            .any(|context| context.text.contains("Use British spelling.")),
        "{:?}",
        now.pending_context_injections
    );
    workflow.continue_agent(&restored, "Go on.").await.unwrap();
    let input = bodies(&server).pop().unwrap()["input"].to_string();
    assert_eq!(input.matches("Use British spelling.").count(), 1, "{input}");
}

/// The roster says what the run's saved result says. A report run never
/// shows as running, and a report that failed, one dropped, and a resume
/// from a checkpoint taken during one leave the agent finished as before.
#[tokio::test]
async fn the_roster_keeps_the_run_s_status_through_a_report() {
    let workspace = Workspace::new();
    let run_dir = workspace.0.join(".run");
    let refuse = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let server = {
        let refuse = refuse.clone();
        edge_server(move |_| {
            refuse
                .load(std::sync::atomic::Ordering::SeqCst)
                .then(refused)
        })
        .await
    };
    let finished = Some(crate::messaging::registry::AgentStatus::Finished(
        AgentRunStatus::Completed,
    ));
    let workflow = Arc::new(report_builder(&server, &run_dir).build().unwrap());
    let first = workflow.run_agent("main", "Hello.").await.unwrap();
    assert_eq!(workflow.agent_status("main"), finished);

    // A report that fails.
    workflow.request_report(&first, None).await.unwrap_err();
    assert_eq!(workflow.agent_status("main"), finished);

    // One dropped while it waits for the model, and a checkpoint taken
    // meanwhile.
    refuse.store(false, std::sync::atomic::Ordering::SeqCst);
    let restored = workflow.agent_result(first.agent_run_id).unwrap();
    let report = tokio::spawn({
        let (workflow, restored) = (workflow.clone(), restored.clone());
        async move { workflow.request_report(&restored, None).await }
    });
    server.wait_for_requests(3).await;
    assert_eq!(workflow.agent_status("main"), finished);
    workflow.checkpoint().await.unwrap();
    let during = latest_checkpoint(&workspace);
    report.abort();
    let _ = report.await;
    assert_eq!(workflow.agent_status("main"), finished);
    drop(workflow);
    let resumed = report_builder(&server, &run_dir)
        .resume_from(&during)
        .build()
        .unwrap();
    assert_eq!(resumed.agent_status("main"), finished);
    assert!(resumed.interrupted_runs().is_empty());
}

/// A dropped report leaves the run's reads as they were. A continuation
/// is still told about a file another agent changed after the run read it.
#[tokio::test]
async fn a_dropped_report_keeps_what_the_run_read() {
    let workspace = Workspace::new();
    let run_dir = workspace.0.join(".run");
    let server = edge_server(|_| None).await;
    let workflow = Arc::new(
        report_builder(&server, &run_dir)
            .context_freshness(crate::freshness::ContextFreshnessConfig::default())
            .build()
            .unwrap(),
    );
    let first = workflow.run_agent("main", "Hello.").await.unwrap();
    let file = workflow.context().workspace.join("notes.txt");
    std::fs::write(&file, "draft").unwrap();
    workflow
        .context()
        .resource_tracker
        .as_ref()
        .unwrap()
        .record_read(
            &crate::freshness::ActorId::new(first.agent_run_id, "main"),
            crate::freshness::ResourceId::File(file.clone()),
        );
    workflow
        .mark_resource_dirty(
            crate::freshness::ActorId::new(uuid::Uuid::new_v4(), "writer"),
            crate::freshness::ResourceId::File(file),
        )
        .await
        .unwrap();
    let report = tokio::spawn({
        let (workflow, first) = (workflow.clone(), first.clone());
        async move { workflow.request_report(&first, None).await }
    });
    server.wait_for_requests(2).await;
    report.abort();
    let _ = report.await;
    let restored = workflow.agent_result(first.agent_run_id).unwrap();
    workflow.continue_agent(&restored, "Go on.").await.unwrap();
    let input = bodies(&server).pop().unwrap()["input"].to_string();
    assert!(
        input.contains("Changed since you last read them"),
        "{input}"
    );
    assert!(input.contains("notes.txt"), "{input}");
}

/// Waits until the report of the run has come and its result is being
/// recorded.
async fn report_came(workflow: &Workflow) {
    let came = tokio::time::timeout(Duration::from_secs(10), async {
        while !workflow.context().reports_in_flight.lock().is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    assert!(came.is_ok());
}

/// A run whose report came counts as running until its result is saved.
/// A continuation and another report asked meanwhile (the save held up
/// here) are refused, as for any running run, and the run goes on once
/// it is saved.
#[tokio::test]
async fn a_run_whose_report_came_runs_until_its_result_is_saved() {
    let workspace = Workspace::new();
    let run_dir = workspace.0.join(".run");
    let server = edge_server(|_| Some(Reply::Stream(report_turn()))).await;
    let workflow = Arc::new(report_builder(&server, &run_dir).build().unwrap());
    let first = workflow.run_agent("main", "Hello.").await.unwrap();
    let hold = workflow.engine.persistence().unwrap().hold_writes().await;
    let report = tokio::spawn({
        let (workflow, first) = (workflow.clone(), first.clone());
        async move { workflow.request_report(&first, None).await }
    });
    server.wait_for_requests(2).await;
    report_came(&workflow).await;
    let continued = tokio::time::timeout(
        Duration::from_secs(5),
        workflow.continue_agent(&first, "Go on."),
    )
    .await;
    let reported = tokio::time::timeout(
        Duration::from_secs(5),
        workflow.request_report(&first, None),
    )
    .await;
    for refused in [continued, reported] {
        assert!(
            matches!(&refused, Ok(Err(WorkflowError::BuilderInvalid(message))) if message.contains("running already")),
            "{refused:?}"
        );
    }
    drop(hold);
    let result = tokio::time::timeout(Duration::from_secs(20), report)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(result.summary, "REPORT: said hello.");
    let recorded = workflow.agent_result(first.agent_run_id).unwrap();
    assert_eq!(recorded.summary, "REPORT: said hello.");
    let went_on = workflow.continue_agent(&recorded, "Go on.").await.unwrap();
    assert_eq!(went_on.summary, "Sure.");
}

/// A checkpoint taken while the result of a report that came is recorded
/// (here, queued for the save before it) records the run and its messages
/// as they were before. A peer's message the report run held back is given
/// once when the run goes on after a resume from it.
#[tokio::test]
async fn a_checkpoint_crossing_a_report_s_save_keeps_its_messages() {
    let workspace = Workspace::new();
    let run_dir = workspace.0.join(".run");
    let release = Arc::new(tokio::sync::Notify::new());
    let server = {
        let release = release.clone();
        ResponsesServer::start_async(move |index, body| {
            let release = release.clone();
            Box::pin(async move {
                if body.contains(REQUESTED) && !body.contains("Go on.") {
                    // The report comes once the peer's message is in.
                    release.notified().await;
                    return Some(Reply::Stream(report_turn()));
                }
                Some(Reply::Stream(text_turn(&format!("t{index}"), "Sure.")))
            })
        })
        .await
    };
    let build = || report_builder(&server, &run_dir).agent("peer", agent_config("Peer"));
    let workflow = Arc::new(build().build().unwrap());
    let first = workflow.run_agent("main", "Hello.").await.unwrap();
    let report = tokio::spawn({
        let (workflow, first) = (workflow.clone(), first.clone());
        async move { workflow.request_report(&first, None).await }
    });
    server.wait_for_requests(2).await;
    workflow
        .context()
        .messages
        .send("peer", None, "main", "Use British spelling.".into(), vec![])
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let hold = workflow.engine.persistence().unwrap().hold_writes().await;
    let checkpoint = tokio::spawn({
        let persistence = workflow.engine.persistence().unwrap().clone();
        let context = workflow.context().clone();
        async move { persistence.save_checkpoint(&context).await }
    });
    // Queued for the writes before the report's result is.
    tokio::time::sleep(Duration::from_millis(300)).await;
    release.notify_one();
    report_came(&workflow).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    drop(hold);
    let crossing = checkpoint.await.unwrap().unwrap();
    tokio::time::timeout(Duration::from_secs(20), report)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    drop(workflow);

    let resumed = build().resume_from(&crossing).build().unwrap();
    let restored = resumed.agent_result(first.agent_run_id).unwrap();
    assert_eq!(restored.summary, "Sure.");
    resumed.continue_agent(&restored, "Go on.").await.unwrap();
    let input = bodies(&server).pop().unwrap()["input"].to_string();
    assert_eq!(input.matches("Use British spelling.").count(), 1, "{input}");
}

/// A streamed model turn calling the probe `count` times.
fn probe_calls_turn(count: usize) -> String {
    let mut events = (0..count)
        .map(|index| {
            json!({"type": "response.output_item.done", "output_index": index, "item": {
                "type": "function_call", "id": format!("fc_m{index}"),
                "call_id": format!("call_m{index}"), "name": "probe", "arguments": "{}",
                "status": "completed",
            }})
        })
        .collect::<Vec<_>>();
    events.push(json!({"type": "response.completed", "response": {
        "id": "resp_many", "object": "response", "created_at": 0, "status": "completed",
        "model": "gpt-5.6-luna", "output": [], "usage": {"input_tokens": 10, "output_tokens": 5},
        "metadata": {},
    }}));
    events
        .iter()
        .map(|event| format!("data: {event}\n\n"))
        .collect()
}

/// A report run the workflow's stop aborts after its grace period, after
/// a turn that took a peer's message, gives the run put back the model
/// call and the message, from the latest task its runtime reported. The
/// run misses the stop. Its driver is held up writing the event log, so the
/// run's events fill their channel and it waits to send more, and messages
/// fill its command channel, so the stop can't queue its cancellation.
#[tokio::test]
async fn a_report_run_aborted_after_the_grace_period_gives_back_what_it_took() {
    let workspace = Workspace::new();
    let run_dir = workspace.0.join(".run");
    let releases = [
        Arc::new(tokio::sync::Notify::new()),
        Arc::new(tokio::sync::Notify::new()),
    ];
    let server = {
        let releases = releases.clone();
        ResponsesServer::start_async(move |index, body| {
            let releases = releases.clone();
            Box::pin(async move {
                if body.contains(REQUESTED) && !body.contains("Go on.") {
                    return match body.matches("function_call_output").count() {
                        // The first waits for the peer's message, then calls.
                        0 => {
                            releases[0].notified().await;
                            Some(Reply::Stream(tool_call_turn("p1", "probe", json!({}))))
                        }
                        // The second makes many calls once the event log is
                        // held up.
                        1 => {
                            releases[1].notified().await;
                            Some(Reply::Stream(probe_calls_turn(60)))
                        }
                        // The next hangs until the run is aborted.
                        _ => None,
                    };
                }
                Some(Reply::Stream(text_turn(&format!("t{index}"), "Sure.")))
            })
        })
        .await
    };
    let build = |grace: Duration| {
        report_builder(&server, &run_dir)
            .agent("peer", agent_config("Peer"))
            // Every event is written as it comes.
            .persistence(
                PersistenceConfig::new(&run_dir)
                    .keep_last_checkpoints(100)
                    .event_flush_interval(Duration::ZERO),
            )
            .cancel_grace_period(grace)
    };
    let workflow = Arc::new(build(Duration::from_millis(100)).build().unwrap());
    let first = workflow.run_agent("main", "Hello.").await.unwrap();
    let report = tokio::spawn({
        let (workflow, first) = (workflow.clone(), first.clone());
        async move { workflow.request_report(&first, None).await }
    });
    let send = |content: String| {
        let workflow = workflow.clone();
        async move {
            workflow
                .context()
                .messages
                .send("peer", None, "main", content, vec![])
                .await
                .unwrap();
        }
    };
    server.wait_for_requests(2).await;
    send("Use British spelling.".into()).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    releases[0].notify_one();
    server.wait_for_requests(3).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let persistence = workflow.engine.persistence().unwrap().clone();
    let held = persistence.hold_event_log().await;
    releases[1].notify_one();
    tokio::time::sleep(Duration::from_millis(300)).await;
    for index in 0..12 {
        send(format!("Note {index}.")).await;
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(workflow.cancel());
    tokio::time::sleep(Duration::from_millis(400)).await;
    drop(held);
    let error = tokio::time::timeout(Duration::from_secs(20), report)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert!(matches!(error, WorkflowError::Cancelled), "{error}");

    let restored = workflow.agent_result(first.agent_run_id).unwrap();
    assert_eq!(restored.status, AgentRunStatus::Completed);
    let (was, now) = (first.task().unwrap(), restored.task().unwrap());
    assert_eq!(
        now.conversation.messages.len(),
        was.conversation.messages.len()
    );
    assert!(now.usage_history.len() > was.usage_history.len());
    assert!(was.latest_request.latest().is_some());
    assert_eq!(now.latest_request, was.latest_request);
    assert!(
        now.pending_context_injections
            .iter()
            .any(|context| context.text.contains("Use British spelling.")),
        "{:?}",
        now.pending_context_injections
    );
    workflow.checkpoint().await.unwrap();
    drop(workflow);
    let resumed = build(Duration::from_secs(10))
        .resume_from(latest_checkpoint(&workspace))
        .build()
        .unwrap();
    let restored = resumed.agent_result(first.agent_run_id).unwrap();
    resumed.continue_agent(&restored, "Go on.").await.unwrap();
    let input = bodies(&server).pop().unwrap()["input"].to_string();
    assert_eq!(input.matches("Use British spelling.").count(), 1, "{input}");
}

/// Stopping the agent stops its run that writes a report, as stopping the
/// run does, though the run doesn't show as running.
#[tokio::test]
async fn stopping_the_agent_stops_its_report() {
    let workspace = Workspace::new();
    let run_dir = workspace.0.join(".run");
    let server = edge_server(|_| None).await;
    let workflow = Arc::new(report_builder(&server, &run_dir).build().unwrap());
    let first = workflow.run_agent("main", "Hello.").await.unwrap();
    let report = tokio::spawn({
        let (workflow, first) = (workflow.clone(), first.clone());
        async move { workflow.request_report(&first, None).await }
    });
    server.wait_for_requests(2).await;
    assert_eq!(
        workflow.agent_status("main"),
        Some(crate::messaging::registry::AgentStatus::Finished(
            AgentRunStatus::Completed
        ))
    );
    let stopped = workflow
        .stop_agent(
            "main",
            StopRequest::new(crate::workflow::stop::StopKind::Operator, "Ctrl-C"),
            RunStopIntent::Relaunch,
        )
        .unwrap();
    assert_eq!(stopped, vec![first.agent_run_id]);
    let error = tokio::time::timeout(Duration::from_secs(20), report)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert!(
        matches!(error, WorkflowError::AgentStopped { .. }),
        "{error}"
    );
    let restored = workflow.agent_result(first.agent_run_id).unwrap();
    assert_eq!(restored.status, AgentRunStatus::Completed);
    assert!(restored.stopped_by.is_none());
    assert_eq!(
        restored.task().unwrap().conversation.messages.len(),
        first.task().unwrap().conversation.messages.len()
    );
}

/// How the task recording a report that came ends early.
#[derive(Clone, Copy, Debug)]
enum CommitDropped {
    /// Before it first runs.
    BeforeItRuns,
    /// While it waits to save the run's task.
    WhileSaving,
}

/// A report that came whose recording task ends early (dropped, as with its
/// runtime) still has the run recorded with it, in memory, and the next
/// checkpoint saves it. The call returns the error that says so, the run is
/// no longer running or asking for a report, and the workflow goes on as
/// usual, also after a resume.
#[tokio::test]
async fn a_report_whose_recording_ends_early_is_recorded_all_the_same() {
    for dropped in [CommitDropped::BeforeItRuns, CommitDropped::WhileSaving] {
        let workspace = Workspace::new();
        let run_dir = workspace.0.join(".run");
        let server = edge_server(|_| Some(Reply::Stream(report_turn()))).await;
        let workflow = Arc::new(report_builder(&server, &run_dir).build().unwrap());
        let first = workflow.run_agent("main", "Hello.").await.unwrap();
        let persistence = workflow.engine.persistence().unwrap().clone();
        let error = match dropped {
            CommitDropped::BeforeItRuns => {
                persistence.abort_report_commits();
                workflow.request_report(&first, None).await.unwrap_err()
            }
            CommitDropped::WhileSaving => {
                let hold = persistence.hold_writes().await;
                let report = tokio::spawn({
                    let (workflow, first) = (workflow.clone(), first.clone());
                    async move { workflow.request_report(&first, None).await }
                });
                server.wait_for_requests(2).await;
                report_came(&workflow).await;
                tokio::time::sleep(Duration::from_millis(100)).await;
                let commits = persistence.report_commits();
                assert_eq!(commits.len(), 1);
                commits[0].abort();
                let error = tokio::time::timeout(Duration::from_secs(20), report)
                    .await
                    .unwrap()
                    .unwrap()
                    .unwrap_err();
                drop(hold);
                error
            }
        };
        assert!(
            matches!(&error, WorkflowError::Channel(message) if message.contains("ended early")),
            "{dropped:?}: {error}"
        );
        assert!(workflow.context().reports_in_flight.lock().is_empty());
        assert!(!workflow.context().registry.is_running(first.agent_run_id));
        let recorded = workflow.agent_result(first.agent_run_id).unwrap();
        assert_eq!(recorded.summary, "REPORT: said hello.", "{dropped:?}");
        assert!(recorded.task().unwrap().handover_requested.is_none());
        workflow.checkpoint().await.unwrap();
        let saved = report_builder(&server, &run_dir)
            .resume_from(latest_checkpoint(&workspace))
            .build()
            .unwrap();
        assert_eq!(
            saved.agent_result(first.agent_run_id).unwrap().summary,
            "REPORT: said hello.",
            "{dropped:?}"
        );
        drop(saved);
        let went_on = workflow.continue_agent(&recorded, "Go on.").await.unwrap();
        assert_eq!(went_on.summary, "Sure.", "{dropped:?}");
        let input = bodies(&server).pop().unwrap()["input"].to_string();
        assert!(
            input.contains("REPORT: said hello."),
            "{dropped:?}: {input}"
        );
    }
}

/// A server whose report request waits for `release`, then answers with
/// `report`. Other requests say "Sure.".
async fn released_report_server(
    release: Arc<tokio::sync::Notify>,
    report: fn() -> Reply,
) -> ResponsesServer {
    ResponsesServer::start_async(move |index, body| {
        let release = release.clone();
        Box::pin(async move {
            if body.contains(REQUESTED) && !body.contains("Go on.") {
                release.notified().await;
                return Some(report());
            }
            Some(Reply::Stream(text_turn(&format!("t{index}"), "Sure.")))
        })
    })
    .await
}

/// Whether checkpoint `path` records the peer's message as held by run
/// `run` and the run's task without it. A resume from it would lose the
/// message, but for the reconciliation on load.
async fn records_the_message_held_without_it(path: &std::path::Path, run: uuid::Uuid) -> bool {
    let state = crate::persistence::PersistenceManager::load_checkpoint(path)
        .await
        .unwrap();
    let held = state
        .message_queues
        .values()
        .flatten()
        .any(|message| message.content.contains("British") && message.is_held_by(run));
    let run_dir = path.parent().unwrap();
    let saved = state
        .agent_results_in(run_dir)
        .unwrap()
        .into_iter()
        .find(|result| result.agent_run_id == run)
        .unwrap();
    let task = saved.task().unwrap();
    held && !serde_json::to_string(task).unwrap().contains("British")
}

/// A checkpoint built while a report that didn't come puts its run back
/// (here, paused after it wrote the task versions it needed) records the
/// messages the run's end held with the run's older saved task. A resume
/// from it gives the peer's message the report run held back once.
#[tokio::test]
async fn a_checkpoint_built_across_a_rollback_gives_the_held_message_once() {
    let workspace = Workspace::new();
    let run_dir = workspace.0.join(".run");
    let release = Arc::new(tokio::sync::Notify::new());
    let server = released_report_server(release.clone(), refused).await;
    let build = || report_builder(&server, &run_dir).agent("peer", agent_config("Peer"));
    let workflow = Arc::new(build().build().unwrap());
    let first = workflow.run_agent("main", "Hello.").await.unwrap();
    let report = tokio::spawn({
        let (workflow, first) = (workflow.clone(), first.clone());
        async move { workflow.request_report(&first, None).await }
    });
    server.wait_for_requests(2).await;
    workflow
        .context()
        .messages
        .send("peer", None, "main", "Use British spelling.".into(), vec![])
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let persistence = workflow.engine.persistence().unwrap().clone();
    let pause = persistence.pause_next_build();
    let checkpoint = tokio::spawn({
        let (persistence, context) = (persistence.clone(), workflow.context().clone());
        async move { persistence.save_checkpoint(&context).await }
    });
    pause.reached.notified().await;
    release.notify_one();
    // Put back as it was, holding the message.
    let restored = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let result = workflow.agent_result(first.agent_run_id).unwrap();
            if !result.task().unwrap().pending_context_injections.is_empty() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    assert!(restored.is_ok());
    pause.resume.notify_one();
    let crossing = checkpoint.await.unwrap().unwrap();
    tokio::time::timeout(Duration::from_secs(20), report)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    drop(workflow);
    assert!(records_the_message_held_without_it(&crossing, first.agent_run_id).await);

    let resumed = build().resume_from(&crossing).build().unwrap();
    let restored = resumed.agent_result(first.agent_run_id).unwrap();
    resumed.continue_agent(&restored, "Go on.").await.unwrap();
    let input = bodies(&server).pop().unwrap()["input"].to_string();
    assert_eq!(input.matches("Use British spelling.").count(), 1, "{input}");
}

/// A report that didn't come keeps its run's ID until the checkpoint that
/// saves the run put back is written. A call dropped while it waits for
/// that checkpoint lets the run go on, and the message its report run held
/// back is given once.
#[tokio::test]
async fn a_report_dropped_while_its_put_back_is_saved_releases_the_run() {
    let workspace = Workspace::new();
    let run_dir = workspace.0.join(".run");
    let release = Arc::new(tokio::sync::Notify::new());
    let server = released_report_server(release.clone(), refused).await;
    let workflow = Arc::new(
        report_builder(&server, &run_dir)
            .agent("peer", agent_config("Peer"))
            .build()
            .unwrap(),
    );
    let first = workflow.run_agent("main", "Hello.").await.unwrap();
    let report = tokio::spawn({
        let (workflow, first) = (workflow.clone(), first.clone());
        async move { workflow.request_report(&first, None).await }
    });
    server.wait_for_requests(2).await;
    workflow
        .context()
        .messages
        .send("peer", None, "main", "Use British spelling.".into(), vec![])
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let pause = workflow.engine.persistence().unwrap().pause_next_build();
    release.notify_one();
    tokio::time::timeout(Duration::from_secs(10), pause.reached.notified())
        .await
        .unwrap();
    // Put back as it was, holding the message, its ID still marked while
    // the checkpoint is written.
    let restored = workflow.agent_result(first.agent_run_id).unwrap();
    assert!(
        !restored
            .task()
            .unwrap()
            .pending_context_injections
            .is_empty()
    );
    assert!(!report.is_finished());
    let held = tokio::time::timeout(
        Duration::from_secs(10),
        workflow.continue_agent(&restored, "Go on."),
    )
    .await
    .expect("a run whose ID is held is refused at once")
    .unwrap_err();
    assert!(held.to_string().contains("running already"), "{held}");
    report.abort();
    assert!(report.await.unwrap_err().is_cancelled());
    let went_on = tokio::time::timeout(
        Duration::from_secs(10),
        workflow.continue_agent(&restored, "Go on."),
    )
    .await
    .expect("the run goes on")
    .unwrap();
    assert_eq!(went_on.status, AgentRunStatus::Completed);
    let input = bodies(&server).pop().unwrap()["input"].to_string();
    assert_eq!(input.matches("Use British spelling.").count(), 1, "{input}");
    assert!(!input.contains(REQUESTED), "{input}");
}

/// A report that came whose task can't be saved (nor at the checkpoint
/// after it) leaves checkpoints with the run's older saved task and the
/// messages its end held. A resume gives the peer's message the report run
/// held back once.
#[tokio::test]
async fn a_report_whose_save_fails_gives_the_held_message_once_after_a_resume() {
    let workspace = Workspace::new();
    let run_dir = workspace.0.join(".run");
    let release = Arc::new(tokio::sync::Notify::new());
    let server = released_report_server(release.clone(), || Reply::Stream(report_turn())).await;
    let build = || report_builder(&server, &run_dir).agent("peer", agent_config("Peer"));
    let workflow = Arc::new(build().build().unwrap());
    let first = workflow.run_agent("main", "Hello.").await.unwrap();
    let report = tokio::spawn({
        let (workflow, first) = (workflow.clone(), first.clone());
        async move { workflow.request_report(&first, None).await }
    });
    server.wait_for_requests(2).await;
    workflow
        .context()
        .messages
        .send("peer", None, "main", "Use British spelling.".into(), vec![])
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    workflow
        .engine
        .persistence()
        .unwrap()
        .fail_task_writes
        .store(true, std::sync::atomic::Ordering::SeqCst);
    release.notify_one();
    let result = tokio::time::timeout(Duration::from_secs(20), report)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(result.summary, "REPORT: said hello.");
    workflow.checkpoint().await.unwrap();
    drop(workflow);
    let latest = latest_checkpoint(&workspace);
    assert!(records_the_message_held_without_it(&latest, first.agent_run_id).await);

    let resumed = build().resume_from(&latest).build().unwrap();
    let restored = resumed.agent_result(first.agent_run_id).unwrap();
    assert_eq!(restored.summary, "Sure.");
    resumed.continue_agent(&restored, "Go on.").await.unwrap();
    let input = bodies(&server).pop().unwrap()["input"].to_string();
    assert_eq!(input.matches("Use British spelling.").count(), 1, "{input}");
}
