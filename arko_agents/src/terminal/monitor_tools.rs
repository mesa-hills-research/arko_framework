//! `monitor_start` and `monitor_control`, the tools an agent watches
//! commands with.

use super::monitor::{CheckChange, MonitorLifetime, clock, minutes_left};
use super::tools::{number, parameter, string, tool_error};
use super::*;
use crate::tool::{Tool, ToolDefinition, ToolError, ToolParameterType, ToolTypeDetails};
use async_trait::async_trait;
use serde_json::{Value, json};
use std::time::SystemTime;

#[derive(Debug, Clone, Copy)]
enum Operation {
    Start,
    Control,
}

/// The tools `monitor_start` and `monitor_control`, which start an agent's
/// monitors and list, rearm, and stop them. See
/// [`TerminalManager::start_monitor`].
/// [`TerminalManager::register_tools`] registers them with the terminal
/// tools. Add their names to an agent's allowlist to offer them.
#[derive(Debug)]
pub struct MonitorTool {
    manager: Arc<TerminalManager>,
    operation: Operation,
}

impl MonitorTool {
    pub const NAMES: [&'static str; 2] = ["monitor_start", "monitor_control"];

    /// Both tools, on `manager`.
    pub fn all(manager: Arc<TerminalManager>) -> Vec<Self> {
        [Operation::Start, Operation::Control]
            .into_iter()
            .map(|operation| Self {
                manager: manager.clone(),
                operation,
            })
            .collect()
    }
}

/// A whole number of minutes, from 1 to `most`.
fn minutes(
    params: &HashMap<String, Value>,
    name: &str,
    most: u64,
) -> std::result::Result<Option<Duration>, ToolError> {
    match number(params, name)? {
        Some(count) if !(1..=most).contains(&count) => Err(ToolError::ParameterValidation {
            param_name: name.into(),
            message: format!("{name} is from 1 to {most}"),
        }),
        count => Ok(count.map(|count| Duration::from_secs(60 * count))),
    }
}

fn optional_string<'a>(
    params: &'a HashMap<String, Value>,
    name: &str,
) -> std::result::Result<Option<&'a str>, ToolError> {
    match params.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(_) => string(params, name).map(Some),
    }
}

#[async_trait]
impl Tool for MonitorTool {
    fn definition(&self) -> ToolDefinition {
        let limits = self.manager.monitor_limits();
        let longest = limits.longest.as_secs() / 60;
        let interval = match limits.alert_interval.as_secs() {
            60 => "once a minute".to_string(),
            _ => format!("once each {}", calls::describe(limits.alert_interval)),
        };
        // Monitors can last while workers run only where the host says
        // whether they do.
        let workers = self.manager.has_worker_liveness();
        let (name, description, mut parameters) = match self.operation {
            Operation::Start => (
                Self::NAMES[0],
                format!(
                    "Watches a command and sends alert notes (at most {interval}) without polling. Without every_seconds, runs continuously and alerts on lines matching pattern. With every_seconds, runs periodically as a check and alerts on state changes. Lasts expires_minutes ({longest} at most), extendable with monitor_control rearm. Set once for one-shot events. {} Use terminal_status for full output, and terminal_control wait to wait for an alert.",
                    if workers {
                        "Set lasts to while_workers_run (until your workers finish), standing (pauses when no workers run and resumes when one starts, for the whole session), or session (for the whole session)."
                    } else {
                        "Set lasts to session to run until stopped or the session ends."
                    }
                ),
                vec![
                    parameter(
                        "command",
                        "Shell command to run. Checks should finish within a few seconds.",
                        true,
                    ),
                    parameter(
                        "pattern",
                        "Regex for line alerts (omit for every line, prefix `(?i)` for case-insensitive). Not for checks.",
                        false,
                    ),
                    parameter(
                        "every_seconds",
                        &format!(
                            "Run as a periodic check every N seconds ({} to {}).",
                            limits.shortest_check.as_secs(),
                            limits.longest_check.as_secs()
                        ),
                        false,
                    ),
                    parameter(
                        "alert_when",
                        "For checks, which change alerts (success, failure, change by default, or output).",
                        false,
                    )
                    .with_enum(["success", "failure", "change", "output"]),
                    parameter(
                        "expires_minutes",
                        &if workers {
                            format!(
                                "Duration in minutes, 1 to {longest} (default {longest}, minimum for while_workers_run, unused for standing or session)."
                            )
                        } else {
                            format!(
                                "Duration in minutes, 1 to {longest} (default {longest}, unused for session)."
                            )
                        },
                        false,
                    ),
                    parameter(
                        "once",
                        "End after the first alert (or immediately if a success/failure check already matches).",
                        false,
                    ),
                    if workers {
                        parameter(
                            "lasts",
                            "while_workers_run continues past expires_minutes until your last worker finishes. standing pauses when no workers run and resumes when one starts, with no expiry. session lasts until stopped or the session ends, with no expiry.",
                            false,
                        )
                        .with_enum(["while_workers_run", "standing", "session"])
                    } else {
                        parameter(
                            "lasts",
                            "Set to session to last until stopped or the session ends, with no expiry.",
                            false,
                        )
                        .with_enum(["session"])
                    },
                ],
            ),
            Operation::Control => (
                Self::NAMES[1],
                format!(
                    "Lists your monitors (action list), keeps a timed one going for longer (rearm), or stops one and its command (stop). rearm sets its end to minutes from now.{}",
                    if workers {
                        " A monitor that lasts while your workers run goes on past that while they do. Standing and session monitors don't expire."
                    } else {
                        " Session monitors don't expire."
                    }
                ),
                vec![
                    parameter("action", "list, rearm or stop.", true)
                        .with_enum(["list", "rearm", "stop"]),
                    parameter("job_id", "The monitor's job ID (not for list).", false),
                    parameter(
                        "minutes",
                        &format!(
                            "For rearm. How long it lasts from now, from 1 to {longest} minutes ({longest} by default)."
                        ),
                        false,
                    ),
                ],
            ),
        };
        for param in &mut parameters {
            match param.name.as_str() {
                "every_seconds" | "expires_minutes" | "minutes" => {
                    param.param_type = ToolParameterType::Integer
                }
                "once" => param.param_type = ToolParameterType::Bool,
                _ => {}
            }
        }
        ToolDefinition {
            name: name.into(),
            description,
            parameters,
            output_based_example: None,
            parallel_safe: false,
            tool_type_details: ToolTypeDetails::DeveloperDefined,
            read_only: false,
            raw_json_schema_override: None,
        }
    }

    fn allow_result_interception(&self) -> bool {
        false
    }

    /// A start waits for a check's first run, at most
    /// [`first_check_wait`](MonitorLimits::first_check_wait).
    fn uses_host_timeout(&self) -> bool {
        false
    }

    fn bind_runtime(&self, task_id: Uuid, sender: mpsc::WeakSender<UserCommand>) {
        self.manager.bind_runtime(task_id, sender);
    }

    async fn execute(
        &self,
        context: &TaskContext<'_>,
        params: HashMap<String, Value>,
    ) -> std::result::Result<String, ToolError> {
        let limits = self.manager.monitor_limits();
        let longest = limits.longest.as_secs() / 60;
        match self.operation {
            Operation::Start => {
                let command = string(&params, "command")?;
                let pattern = optional_string(&params, "pattern")?;
                let every = number(&params, "every_seconds")?;
                let when = optional_string(&params, "alert_when")?;
                let mut options = match (every, pattern) {
                    (Some(_), Some(_)) => {
                        return Err(ToolError::ParameterValidation {
                            param_name: "pattern".into(),
                            message: "pattern is for watching lines, and every_seconds makes the command a check. Give one or the other".into(),
                        });
                    }
                    (Some(every), None) => {
                        let when = match when {
                            None => CheckChange::Change,
                            Some(name) => CheckChange::from_name(name).ok_or_else(|| {
                                ToolError::ParameterValidation {
                                    param_name: "alert_when".into(),
                                    message: "alert_when is success, failure, change or output"
                                        .into(),
                                }
                            })?,
                        };
                        MonitorOptions::check(every, when)
                    }
                    (None, pattern) => {
                        if when.is_some() {
                            return Err(ToolError::ParameterValidation {
                                param_name: "alert_when".into(),
                                message: "alert_when is for a check, so give every_seconds too"
                                    .into(),
                            });
                        }
                        MonitorOptions::lines(pattern.map(str::to_string))
                    }
                };
                if super::tools::boolean(&params, "once", false)? {
                    options = options.once();
                }
                if let Some(lasts) = optional_string(&params, "lasts")? {
                    options = options.with_lifetime(self.lifetime(lasts)?);
                }
                if options.lifetime.expires() {
                    options = options.with_expiry(
                        minutes(&params, "expires_minutes", longest)?.unwrap_or(limits.longest),
                    );
                }
                Ok(self
                    .manager
                    .start_monitor(context, command, options)
                    .await
                    .map_err(tool_error)?
                    .summary)
            }
            Operation::Control => {
                let action = string(&params, "action")?;
                if action == "list" {
                    return serde_json::to_string(&self.list(context.task_id)).map_err(tool_error);
                }
                let id = Uuid::parse_str(string(&params, "job_id")?).map_err(tool_error)?;
                match action {
                    "rearm" => {
                        let (once, lifetime) = {
                            let job = self
                                .manager
                                .owned(context.task_id, id)
                                .map_err(tool_error)?;
                            let data = job.data.lock().unwrap();
                            match data.record.monitor.as_ref() {
                                None => {
                                    return Err(tool_error(format!("job {id} isn't a monitor")));
                                }
                                Some(_) if !data.running() => {
                                    return Err(tool_error(format!(
                                        "monitor {id} has ended. monitor_start starts a new one"
                                    )));
                                }
                                Some(monitor) => (monitor.once, monitor.lifetime),
                            }
                        };
                        match lifetime {
                            MonitorLifetime::Session => {
                                return Ok(format!(
                                    "Monitor {id} lasts for this session, so it doesn't expire and needs no rearm."
                                ));
                            }
                            MonitorLifetime::Standing => {
                                return Ok(format!(
                                    "Monitor {id} is a standing monitor, so it doesn't expire and needs no rearm."
                                ));
                            }
                            MonitorLifetime::Timed | MonitorLifetime::WhileWorkersRun => {}
                        }
                        let lasts = minutes(&params, "minutes", longest)?.unwrap_or(limits.longest);
                        let ends =
                            self.manager
                                .rearm(context.task_id, id, lasts)
                                .map_err(|error| match error {
                                    TerminalError::Finished => tool_error(format!(
                                        "monitor {id} has ended. monitor_start starts a new one"
                                    )),
                                    error => tool_error(error),
                                })?;
                        Ok(format!(
                            "Monitor {id} now ends at {}, in {}{}.{}",
                            clock(ends),
                            minutes_left(
                                ends.duration_since(SystemTime::now()).unwrap_or_default()
                            ),
                            match lifetime {
                                MonitorLifetime::WhileWorkersRun => {
                                    ", or later while your workers run"
                                }
                                _ => "",
                            },
                            if once {
                                " Its first alert ends it sooner."
                            } else {
                                ""
                            }
                        ))
                    }
                    "stop" => {
                        let (monitor, ended) = {
                            let job = self
                                .manager
                                .owned(context.task_id, id)
                                .map_err(tool_error)?;
                            let data = job.data.lock().unwrap();
                            (
                                data.record.monitor.is_some(),
                                data.record.state.is_terminal(),
                            )
                        };
                        if !monitor {
                            return Err(tool_error(format!(
                                "job {id} isn't a monitor. terminal_control cancel stops other jobs"
                            )));
                        }
                        if ended {
                            return Err(tool_error(format!("monitor {id} has ended already")));
                        }
                        self.manager
                            .cancel(context.task_id, id)
                            .map_err(tool_error)?;
                        Ok(format!("Stopped monitor {id}."))
                    }
                    _ => Err(tool_error("action is list, rearm or stop")),
                }
            }
        }
    }
}

impl MonitorTool {
    /// The lifetime `lasts` names (`session`, or where the host reports worker
    /// liveness, `while_workers_run` and `standing` too, with spaces or hyphens
    /// accepted).
    fn lifetime(&self, lasts: &str) -> std::result::Result<MonitorLifetime, ToolError> {
        let name = lasts.trim().to_ascii_lowercase().replace([' ', '-'], "_");
        match name.as_str() {
            "session" => Ok(MonitorLifetime::Session),
            "while_workers_run" | "standing" => {
                if !self.manager.has_worker_liveness() {
                    return Err(ToolError::ParameterValidation {
                        param_name: "lasts".into(),
                        message: "you have no workers here, so use session or leave out lasts"
                            .into(),
                    });
                }
                Ok(if name == "standing" {
                    MonitorLifetime::Standing
                } else {
                    MonitorLifetime::WhileWorkersRun
                })
            }
            _ => Err(ToolError::ParameterValidation {
                param_name: "lasts".into(),
                message: if self.manager.has_worker_liveness() {
                    "lasts takes while_workers_run, standing or session, or leave it out".into()
                } else {
                    "lasts takes session, or leave it out".into()
                },
            }),
        }
    }

    /// `owner`'s running monitors, as `monitor_control list` gives them.
    fn list(&self, owner: Uuid) -> Vec<Value> {
        let now = SystemTime::now();
        let workers = self.manager.workers_running(owner);
        self.manager
            .jobs()
            .into_iter()
            .filter(|job| job.owner == owner)
            .filter_map(|job| match job.kind {
                JobKind::Monitor(info) => {
                    let mut entry = json!({
                        "job_id": job.job_id,
                        "command": job.label,
                        "watching": info.trigger.watching(),
                        "alerts": info.alerts,
                    });
                    match info.lifetime {
                        MonitorLifetime::Timed => {
                            let left = info.expires_at.duration_since(now).unwrap_or_default();
                            entry["ends_in_minutes"] = json!((left.as_secs() + 30) / 60);
                        }
                        MonitorLifetime::WhileWorkersRun => {
                            // Past its time, by the clock its timing goes by.
                            let past =
                                self.manager.owned(owner, job.job_id).is_ok_and(|job| {
                                    job.data.lock().unwrap().monitor.as_ref().is_some_and(
                                        |arming| {
                                            arming.expires.is_some_and(|expires| {
                                                expires <= tokio::time::Instant::now()
                                            })
                                        },
                                    )
                                });
                            if workers && past {
                                entry["ends"] = json!("after your last worker finishes");
                            } else {
                                let left = info.expires_at.duration_since(now).unwrap_or_default();
                                entry["ends_in_minutes"] = json!((left.as_secs() + 30) / 60);
                            }
                            entry["lasts"] = json!("while_workers_run");
                        }
                        MonitorLifetime::Session => {
                            entry["lasts"] = json!("session");
                            entry["ends"] = json!("when stopped or this session ends");
                        }
                        MonitorLifetime::Standing => {
                            entry["lasts"] = json!("standing");
                            entry["paused"] = json!(info.paused);
                            entry["status"] = json!(if info.paused {
                                "paused until a worker starts"
                            } else {
                                "active"
                            });
                            entry["ends"] = json!("when stopped or this session ends");
                        }
                    }
                    if info.once {
                        entry["once"] = json!(true);
                    }
                    Some(entry)
                }
                _ => None,
            })
            .collect()
    }
}
