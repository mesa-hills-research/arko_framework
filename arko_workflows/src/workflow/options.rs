//! Options for a single agent run.

use std::path::{Path, PathBuf};

use crate::error::WorkflowError;

/// Options for one agent run, for [`Workflow::run_agent_with`] and
/// [`Workflow::spawn_agent_with`]. `RunOptions::default()` runs as
/// [`Workflow::run_agent`] does.
///
/// [`Workflow::run_agent_with`]: crate::Workflow::run_agent_with
/// [`Workflow::spawn_agent_with`]: crate::Workflow::spawn_agent_with
/// [`Workflow::run_agent`]: crate::Workflow::run_agent
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct RunOptions {
    /// The run's working directory instead of the workflow's workspace. The
    /// directory must exist. Relative paths resolve against the workflow's
    /// workspace. Shell, terminal, and file tools work there, path checks
    /// allow it, and skills load from it. The task saves it as
    /// [`current_working_directory`](arko_agents::Task::current_working_directory)
    /// across continuations, resumes, and recoveries.
    pub workspace: Option<PathBuf>,
    /// Images after the prompt text in the first message
    /// ([`initial_task_images`](arko_agents::Task::initial_task_images)). A
    /// handover starts the new conversation with them again. If the model
    /// can't accept an image, the workflow returns
    /// `WorkflowError::BuilderInvalid` before starting the run. See
    /// [`arko_ai::Model::image_refusal`] for the reason.
    pub images: Vec<arko_ai::Image>,
    /// The configuration the run starts with, in place of its agent's
    /// registered one (see [`RunOptions::config`]).
    pub config: Option<arko_agents::AgentConfig>,
    /// The run may end without a reply (see [`RunOptions::reply_optional`]).
    pub reply_optional: bool,
}

// By hand, since a configuration has no `PartialEq` of its own, so two are equal
// when they save the same.
impl PartialEq for RunOptions {
    fn eq(&self, other: &Self) -> bool {
        let saved = |config: &Option<arko_agents::AgentConfig>| {
            config
                .as_ref()
                .map(|config| serde_json::to_value(config).ok())
        };
        self.workspace == other.workspace
            && self.images == other.images
            && saved(&self.config) == saved(&other.config)
            && self.reply_optional == other.reply_optional
    }
}

impl Eq for RunOptions {}

impl RunOptions {
    /// Options that change nothing.
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts the run with `config` instead of the registered agent
    /// configuration. You can change the model, provider, runtime (an API
    /// model, a ChatGPT sign-in, or Claude Code), instructions, or tools
    /// without rebuilding the workflow. The agent keeps its name, notes,
    /// messages, subagents, and budget. The model in `config` determines
    /// image support.
    ///
    /// The workflow adds its tools as usual. Tools listed in `config` must be
    /// registered for the agent to be offered (`resume_only_agent_tool`
    /// counts).
    ///
    /// The task keeps `config` across continuations, handovers, and
    /// checkpoint resumes. As with [`ContinueOptions::reconfigure`], the task
    /// is marked [`reconfigured`](arko_agents::Task::reconfigured). A resume
    /// skips the comparison with the registered configuration.
    pub fn config(mut self, config: arko_agents::AgentConfig) -> Self {
        self.config = Some(config);
        self
    }

    /// Runs the agent in `workspace`. See [`RunOptions::workspace`].
    pub fn workspace(mut self, workspace: impl Into<PathBuf>) -> Self {
        self.workspace = Some(workspace.into());
        self
    }

    /// Sends `images` with the prompt. See [`RunOptions::images`].
    pub fn images(mut self, images: impl IntoIterator<Item = arko_ai::Image>) -> Self {
        self.images = images.into_iter().collect();
        self
    }

    /// Allows a run to end without a reply when `optional` is true. For
    /// example, a run started for news rather than a user message may need no
    /// reply. The setting defaults to off. It leaves the agent's prompt
    /// unchanged, so say when a reply is optional in the agent or run prompt.
    ///
    /// If a text reply ends the task
    /// ([`ends_task_with_text`](arko_agents::AgentToolConfig::ends_task_with_text)),
    /// a response with neither text nor a tool call completes it with an
    /// empty summary instead of prompting for a reply. Other agents can call
    /// `complete_task` with an empty summary.
    ///
    /// A resume after a pause or crash keeps the setting
    /// ([`Task::reply_optional`](arko_agents::Task::reply_optional)). Each
    /// continuation sets it anew ([`ContinueOptions::reply_optional`]).
    pub fn reply_optional(mut self, optional: bool) -> Self {
        self.reply_optional = optional;
        self
    }
}

/// Options for continuing an agent run, for
/// [`Workflow::continue_agent_with`] and [`Workflow::restart_with`].
/// `ContinueOptions::default()` continues as [`Workflow::continue_agent`]
/// does.
///
/// [`Workflow::continue_agent_with`]: crate::Workflow::continue_agent_with
/// [`Workflow::restart_with`]: crate::Workflow::restart_with
/// [`Workflow::continue_agent`]: crate::Workflow::continue_agent
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct ContinueOptions {
    /// Images that go with the prompt, after its text in the same message.
    /// An image the agent's model can't take is refused
    /// (`WorkflowError::BuilderInvalid` with
    /// [`arko_ai::Model::image_refusal`]'s reason), before the run goes on.
    pub images: Vec<arko_ai::Image>,
    /// The configuration the run continues with, in place of the one saved
    /// in its task (see [`ContinueOptions::reconfigure`]).
    pub config: Option<arko_agents::AgentConfig>,
    /// The message the run's conversation is cut back to first, by its
    /// index (see [`ContinueOptions::cut_back_to`]).
    pub cut_back_to: Option<usize>,
    /// The working directory the run goes on in (see
    /// [`ContinueOptions::workspace`]).
    pub workspace: Option<PathBuf>,
    /// The run may end without a reply (see
    /// [`ContinueOptions::reply_optional`]).
    pub reply_optional: bool,
}

impl ContinueOptions {
    /// Options that change nothing.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sends `images` with the prompt. See [`ContinueOptions::images`].
    pub fn images(mut self, images: impl IntoIterator<Item = arko_ai::Image>) -> Self {
        self.images = images.into_iter().collect();
        self
    }

    /// Replaces the saved configuration with `config` for this and later
    /// turns. You can switch between a chat (no tools) and an agent (tools),
    /// for example. The model must stay the same. The conversation, prompt
    /// cache key, and run ID stay with the run.
    ///
    /// The new configuration supplies the tools and system message. The
    /// workflow adds its tools as for a new run (none for a chat). The next
    /// request rewrites the provider's prompt cache. Claude Code resumes the
    /// session with the new flags and prompt.
    ///
    /// Resuming from a checkpoint keeps this configuration without comparing
    /// it to the registered one. Only [`Workflow::continue_agent_with`] and
    /// [`Workflow::restart_with`] for a continued run accept this option.
    /// Other calls return `BuilderInvalid`.
    ///
    /// [`Workflow::continue_agent_with`]: crate::Workflow::continue_agent_with
    /// [`Workflow::restart_with`]: crate::Workflow::restart_with
    pub fn reconfigure(mut self, config: arko_agents::AgentConfig) -> Self {
        self.config = Some(config);
        self
    }

    /// Replaces the conversation message at `index` with the prompt. Use the
    /// `index` field of a turn returned by
    /// [`user_turns`](arko_agents::Task::user_turns). Edit the prompt or send
    /// the same one to regenerate the response. The cut
    /// removes all messages from `index` onward, including pending calls,
    /// results, questions, and pauses. See
    /// [`Task::cut_back`](arko_agents::Task::cut_back).
    ///
    /// Index `0` starts the conversation over under the same run ID. The
    /// prompt gets the workflow's notes and recipient list as for a new run.
    /// Notes in removed messages are delivered again except for one-time
    /// notes. Messages from other agents aren't redelivered. Claude Code
    /// resumes the session at the reply before the cut.
    ///
    /// [`Workflow::continue_agent_with`] accepts this option for any inactive
    /// run (completed, waiting for input, paused, cancelled, failed, or
    /// interrupted). `Workflow::restart_with` accepts it only for
    /// `Restart::Continue`.
    ///
    /// [`Workflow::continue_agent_with`]: crate::Workflow::continue_agent_with
    pub fn cut_back_to(mut self, index: usize) -> Self {
        self.cut_back_to = Some(index);
        self
    }

    /// Continues the run in `workspace`. For example, a chat can become an
    /// agent working in a folder. As with [`RunOptions::workspace`], the
    /// directory must exist and relative paths resolve against the workflow's
    /// workspace. Tools work there, path checks allow it, and skills load
    /// from it.
    ///
    /// Moving a run rewrites the system prompt because it may name the
    /// directory. A Claude Code session stays in its original directory so
    /// the CLI can find it. The run's tools use the new directory. Use this
    /// option with [`Workflow::continue_agent_with`] or with
    /// `Workflow::restart_with` for `Restart::Continue`.
    ///
    /// [`Workflow::continue_agent_with`]: crate::Workflow::continue_agent_with
    pub fn workspace(mut self, workspace: impl Into<PathBuf>) -> Self {
        self.workspace = Some(workspace.into());
        self
    }

    /// Allows the continued run to end without a reply when `optional` is
    /// true (see [`RunOptions::reply_optional`]). A continuation without it
    /// requires a reply again.
    ///
    /// [`Workflow::continue_agent_with`], [`Workflow::reopen_agent_with`],
    /// and [`Workflow::restart_with`] accept this option. A recovered run
    /// ([`Restart::Recover`]) uses the setting saved in its task.
    ///
    /// [`Workflow::continue_agent_with`]: crate::Workflow::continue_agent_with
    /// [`Workflow::reopen_agent_with`]: crate::Workflow::reopen_agent_with
    /// [`Workflow::restart_with`]: crate::Workflow::restart_with
    /// [`Restart::Recover`]: crate::Restart::Recover
    pub fn reply_optional(mut self, optional: bool) -> Self {
        self.reply_optional = optional;
        self
    }
}

/// `workspace` as a run's working directory, resolved against the
/// workflow's `base` when relative, made absolute with `.` and `..` resolved
/// lexically (as the workflow's own workspace is), and required to be an
/// existing directory.
pub(crate) fn run_workspace(base: &Path, workspace: &Path) -> Result<PathBuf, WorkflowError> {
    let joined = if workspace.is_absolute() {
        workspace.to_path_buf()
    } else {
        base.join(workspace)
    };
    let absolute = std::path::absolute(&joined).map_err(|error| {
        WorkflowError::BuilderInvalid(format!(
            "workspace '{}' can't be made absolute: {error}",
            workspace.display()
        ))
    })?;
    let normalized = arko_agents::utils::normalize_path(&absolute);
    if !normalized.is_dir() {
        return Err(WorkflowError::BuilderInvalid(format!(
            "workspace '{}' does not exist or is not a directory",
            normalized.display()
        )));
    }
    Ok(normalized)
}
