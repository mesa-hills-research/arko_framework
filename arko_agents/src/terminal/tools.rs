use super::*;
use crate::tool::{
    PromptCacheWindow, Tool, ToolDefinition, ToolError, ToolParameterDefinition, ToolParameterType,
    ToolTypeDetails,
};
use async_trait::async_trait;
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy)]
enum Operation {
    Start,
    Status,
    Input,
    Control,
}

#[derive(Debug)]
pub struct TerminalTool {
    manager: Arc<TerminalManager>,
    operation: Operation,
}
impl TerminalTool {
    pub const NAMES: [&'static str; 4] = [
        "terminal_start",
        "terminal_status",
        "terminal_input",
        "terminal_control",
    ];
    pub fn all(manager: Arc<TerminalManager>) -> Vec<Self> {
        [
            Operation::Start,
            Operation::Status,
            Operation::Input,
            Operation::Control,
        ]
        .into_iter()
        .map(|operation| Self {
            manager: manager.clone(),
            operation,
        })
        .collect()
    }
}
pub(super) fn parameter(name: &str, description: &str, required: bool) -> ToolParameterDefinition {
    ToolParameterDefinition {
        name: name.into(),
        description: description.into(),
        param_type: ToolParameterType::String,
        required,
        is_path: false,
        flag: None,
        default_value: None,
        enum_values: None,
    }
}
pub(super) fn string<'a>(
    params: &'a HashMap<String, Value>,
    name: &str,
) -> std::result::Result<&'a str, ToolError> {
    params
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| ToolError::ParameterValidation {
            param_name: name.into(),
            message: "expected a string".into(),
        })
}
/// A whole-number parameter, a number, or text holding one (as calls saved
/// before the parameters were integers give it).
pub(super) fn number(
    params: &HashMap<String, Value>,
    name: &str,
) -> std::result::Result<Option<u64>, ToolError> {
    params
        .get(name)
        .map(|value| {
            crate::tool::definition::integer_argument(value)
                .and_then(|number| u64::try_from(number).ok())
                .ok_or_else(|| ToolError::ParameterValidation {
                    param_name: name.into(),
                    message: "expected a whole number, 0 or more".into(),
                })
        })
        .transpose()
}
pub(super) fn boolean(
    params: &HashMap<String, Value>,
    name: &str,
    default: bool,
) -> std::result::Result<bool, ToolError> {
    match params.get(name) {
        None => Ok(default),
        Some(Value::Bool(value)) => Ok(*value),
        Some(Value::String(value)) if value == "true" || value == "false" => Ok(value == "true"),
        _ => Err(ToolError::ParameterValidation {
            param_name: name.into(),
            message: "expected true or false".into(),
        }),
    }
}
fn revision(params: &HashMap<String, Value>) -> std::result::Result<u64, ToolError> {
    number(params, "revision")?.ok_or_else(|| ToolError::MissingParameter {
        param_name: "revision".into(),
    })
}
pub(super) fn tool_error(error: impl std::fmt::Display) -> ToolError {
    ToolError::ExecutionFailed(error.to_string())
}

/// How long `terminal_control wait` lasts without `wait_ms` when the prompt
/// cache sets no deadline.
const DEFAULT_WAIT_FALLBACK: Duration = Duration::from_secs(30);

impl TerminalTool {
    /// `terminal_control wait`. It lasts as long as the agent asks, up to
    /// the longest wait that ends before its prompt cache lapses, which a
    /// longer request is cut to, and the result says so. Without `wait_ms`,
    /// it defaults to the prompt-cache cap (or [`DEFAULT_WAIT_FALLBACK`] if
    /// no cache deadline is set). The job's end, its request for input,
    /// context that arrives for the agent (a monitor's alert among it) and
    /// a stop end it sooner, and with `revision` so does new output.
    async fn wait(
        &self,
        context: &TaskContext<'_>,
        id: Uuid,
        params: &HashMap<String, Value>,
    ) -> std::result::Result<Value, ToolError> {
        let started = tokio::time::Instant::now();
        let revision = number(params, "revision")?;
        let asked = number(params, "wait_ms")?.map(Duration::from_millis);
        // One deadline from the start, down to the manager's timer, so the
        // time the job's lookup and lock take comes out of the wait.
        let (wait, cut_from) = match asked {
            Some(asked) => {
                let wait = context.prompt_cache.cap(started, asked);
                (wait, (wait < asked).then_some(asked))
            }
            None => {
                let wait = context
                    .prompt_cache
                    .deadline(started)
                    .map_or(DEFAULT_WAIT_FALLBACK, |deadline| {
                        deadline.saturating_duration_since(started)
                    });
                (wait, None)
            }
        };
        let deadline = started.checked_add(wait);
        let owner = context.task_id;
        let waited = async {
            match revision {
                Some(revision) => {
                    self.manager
                        .wait_for_change(owner, id, revision, deadline)
                        .await
                }
                None => self.manager.wait_for_end(owner, id, deadline).await,
            }
        };
        let (snapshot, ran_out) = tokio::select! {
            biased;
            waited = waited => waited,
            () = context.context_arrived.arrived() => {
                self.manager.status(owner, id, None).map(|snapshot| (snapshot, false))
            }
            () = context.stop.stopping() => {
                self.manager.status(owner, id, None).map(|snapshot| (snapshot, false))
            }
        }
        .map_err(tool_error)?;
        let mut result = serde_json::to_value(&snapshot).map_err(tool_error)?;
        if ran_out && let Some(asked) = cut_from {
            result["note"] = cut_note(asked, wait, &context.prompt_cache).into();
        }
        Ok(result)
    }
}

/// What a wait that ran to the longest wait tells the agent, which asked for
/// `asked`.
fn cut_note(asked: Duration, waited: Duration, cache: &PromptCacheWindow) -> String {
    let start = format!(
        "The wait ended after {}, not the {} you asked for",
        describe(waited),
        describe(asked)
    );
    match (cache.lifetime, cache.lapses_at()) {
        (_, Some(at)) => format!(
            "{start}, because your prompt cache lapses at {}. Call terminal_control wait again to keep waiting.",
            super::monitor::clock_seconds(at)
        ),
        (arko_ai::PromptCacheLifetime::Known(_), None) => format!(
            "{start}, because it can't tell when your prompt cache lapses. Call terminal_control wait again to keep waiting."
        ),
        _ => format!(
            "{start}, the longest a wait lasts here. Call terminal_control wait again to keep waiting."
        ),
    }
}

/// `45 s`, `4 min 30 s`, `27 min`, `10 h 48 min`.
pub(super) fn describe(duration: Duration) -> String {
    let total = duration.as_secs_f64().round() as u64;
    let (hours, minutes, seconds) = (total / 3600, total % 3600 / 60, total % 60);
    // An hour or more leaves out the seconds.
    let seconds = if hours > 0 { 0 } else { seconds };
    let parts: Vec<String> = [(hours, "h"), (minutes, "min"), (seconds, "s")]
        .into_iter()
        .filter(|(number, _)| *number > 0)
        .map(|(number, unit)| format!("{number} {unit}"))
        .collect();
    if parts.is_empty() {
        "less than a second".to_string()
    } else {
        parts.join(" ")
    }
}

#[async_trait]
impl Tool for TerminalTool {
    fn definition(&self) -> ToolDefinition {
        let (name, description, parameters) = match self.operation {
            Operation::Start => (
                Self::NAMES[0],
                "Starts a command in the background and returns its job ID at once, so you can go on with other work. A terminal update tells you when the job finishes, and when it seems to wait for input. Read its output with terminal_status and answer it with terminal_input.",
                vec![
                    parameter(
                        "command",
                        "The command, for the configured shell (by default `/bin/sh -c` on Unix and `cmd.exe /D /S /C` on Windows).",
                        true,
                    ),
                    parameter(
                        "terminal",
                        "true (the default): run it in a terminal (a PTY), as programs run for a person. false: with plain pipes.",
                        false,
                    ),
                    parameter(
                        "detect_prompts",
                        "true (the default): also tell you when its output looks like a prompt waiting for input.",
                        false,
                    ),
                    parameter(
                        "timeout_ms",
                        "Stop the job after this many milliseconds (default: no limit).",
                        false,
                    ),
                ],
            ),
            Operation::Status => (
                Self::NAMES[1],
                "Shows a job's state and latest output. Pass the `output.end` of your last read as after_output to get only what's new. `gap: true` means part of that output is no longer kept: the file at `log_path` has it all, unless `log_truncated`. `input` is set while the job seems to wait for input: source `program` means the program asked for it, and `prompt_rule` that its output looks like a prompt. A job with no new output may still be working.",
                vec![
                    parameter("job_id", "The job's ID.", true),
                    parameter(
                        "after_output",
                        "The `output.end` of your last read, to get only the output after it.",
                        false,
                    ),
                ],
            ),
            Operation::Input => (
                Self::NAMES[2],
                "Sends text to a running job, exactly as given. End a line with \\n (\\r in a terminal on Windows), or leave it out to send a single key. Give the job's latest revision, so input never goes to a prompt you haven't seen: if the job changed since, the input is refused, so read its status again. If input can't be fully delivered, the job is stopped. A job's request for input doesn't allow anything your task doesn't.",
                vec![
                    parameter("job_id", "The job's ID.", true),
                    parameter(
                        "revision",
                        "The job's latest revision, from terminal_status or a terminal update.",
                        true,
                    ),
                    parameter("text", "The exact input, 1 to 4,096 bytes.", true),
                ],
            ),
            Operation::Control => (
                Self::NAMES[3],
                "Lists your jobs (`list`), waits for a job or a monitor (`wait`), cancels a job and its child processes (`cancel`), or forgets a finished job while keeping its log (`forget`). A wait returns when the job ends or asks for input, when context such as a monitor's alert arrives for you, or shortly before your prompt cache lapses. With `revision` it also returns at new output.",
                vec![
                    parameter("action", "list, wait, cancel or forget.", true)
                        .with_enum(["list", "wait", "cancel", "forget"]),
                    parameter("job_id", "The job's ID (not for list).", false),
                    parameter(
                        "revision",
                        "wait: the job's latest revision you saw, to return at its next change, new output included.",
                        false,
                    ),
                    parameter(
                        "wait_ms",
                        "wait: a shorter limit in milliseconds, for when you must act sooner.",
                        false,
                    ),
                ],
            ),
        };
        let mut parameters = parameters;
        for param in &mut parameters {
            match param.name.as_str() {
                "terminal" | "detect_prompts" => param.param_type = ToolParameterType::Bool,
                "timeout_ms" | "after_output" | "revision" | "wait_ms" => {
                    param.param_type = ToolParameterType::Integer
                }
                _ => {}
            }
        }
        ToolDefinition {
            name: name.into(),
            description: description.into(),
            parameters,
            output_based_example: None,
            parallel_safe: false,
            tool_type_details: ToolTypeDetails::DeveloperDefined,
            // The others start, type into, or stop jobs.
            read_only: matches!(self.operation, Operation::Status),
            raw_json_schema_override: None,
        }
    }
    fn allow_result_interception(&self) -> bool {
        false
    }
    /// Jobs run in the background with their own deadlines, and waits end
    /// before the agent's prompt cache lapses.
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
        let result = match self.operation {
            Operation::Start => {
                let command = string(&params, "command")?;
                let options = StartOptions {
                    terminal: boolean(&params, "terminal", true)?,
                    detect_prompts: boolean(&params, "detect_prompts", true)?,
                    timeout: number(&params, "timeout_ms")?.map(Duration::from_millis),
                    ..Default::default()
                };
                io::prepare_memory_limit(&self.manager.config).await;
                serde_json::to_value(
                    self.manager
                        .start(context, command, options)
                        .map_err(tool_error)?,
                )
                .map_err(tool_error)?
            }
            Operation::Status => serde_json::to_value(
                self.manager
                    .status(
                        context.task_id,
                        Uuid::parse_str(string(&params, "job_id")?).map_err(tool_error)?,
                        number(&params, "after_output")?,
                    )
                    .map_err(tool_error)?,
            )
            .map_err(tool_error)?,
            Operation::Input => {
                self.manager
                    .input(
                        context.task_id,
                        Uuid::parse_str(string(&params, "job_id")?).map_err(tool_error)?,
                        revision(&params)?,
                        string(&params, "text")?.to_string(),
                    )
                    .await
                    .map_err(tool_error)?;
                json!({"input_written": true})
            }
            Operation::Control => {
                let action = string(&params, "action")?;
                if action == "list" {
                    let jobs = self.manager.jobs.lock().unwrap();
                    Value::Array(jobs.values().filter_map(|job| {
                        let data = job.data.lock().unwrap();
                        (data.record.owner == context.task_id && !data.record.held).then(|| json!({"job_id":data.record.job_id,"state":data.record.state,"revision":data.record.revision}))
                    }).collect())
                } else {
                    let id = Uuid::parse_str(string(&params, "job_id")?).map_err(tool_error)?;
                    match action {
                        "wait" => self.wait(context, id, &params).await?,
                        "cancel" => {
                            self.manager
                                .cancel(context.task_id, id)
                                .map_err(tool_error)?;
                            json!({"cancellation_requested":true})
                        }
                        "forget" => {
                            self.manager
                                .forget(context.task_id, id)
                                .map_err(tool_error)?;
                            json!({"forgotten":true})
                        }
                        _ => return Err(tool_error("unknown terminal action")),
                    }
                }
            }
        };
        serde_json::to_string(&result).map_err(tool_error)
    }
}
