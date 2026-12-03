//! Agents whose model runs in Claude Code.
//!
//! An agent whose model is a [`Provider::ClaudeCode`](arko_ai::Provider::ClaudeCode)
//! model (for example `Model::claude_code(Model::anthropic_claude_opus_5_5())`)
//! runs in a session of the user's installed Claude Code CLI, under its login,
//! instead of through [`LLMClient`](arko_ai::LLMClient) requests. Claude Code
//! runs the agent loop. The arko runtime drives the session and keeps the task,
//! its events, commands, approvals and handovers as for any other agent:
//!
//! - The agent's arko tools (`complete_task`, `ask_user`, a workflow's
//!   `send_message`, custom tools) are served to Claude Code in-process, as
//!   the MCP server `arko`. The model sees them as `mcp__arko__<name>`. They
//!   run as they do for any agent, with the execution middleware, result
//!   interception and time limits.
//! - Claude Code's own tools ([`BUILT_IN_TOOLS`], such as `Read`, `Edit`, `Bash`)
//!   are offered when `available_tool_names` lists them, and only then. Every
//!   call, built-in or arko, first passes the runtime's gate for auto-approval or
//!   an approval wait, the workspace path policy, and (for built-ins) the
//!   execution middleware's `before`. Claude Code runs a built-in itself, so
//!   its output can't be intercepted and arko's per-tool time limit doesn't
//!   apply. [`AgentConfig::validate`](crate::AgentConfig::validate) rejects
//!   those settings for built-ins.
//! - Environment details, reminders, the system prompt (appended to Claude
//!   Code's, or replacing it), workflow context updates and handovers work as
//!   for other agents.
//! - Instead of handing over, the agent can have Claude Code compact its
//!   conversation in the session, with Claude Code's own `/compact`
//!   ([`HandoverConfig::compact_in_claude_code`](crate::handover::HandoverConfig::compact_in_claude_code)).
//!   Each compaction is reported as
//!   [`AgentEvent::ConversationCompacted`](crate::runtime::event::AgentEvent::ConversationCompacted).
//!
//! [`ClaudeCodeSettings`] sets how the CLI runs.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Claude Code built-in tools this crate knows, as of Claude Code 2.1.
/// `available_tool_names` may name others the installed CLI has. They are
/// offered as built-ins too. `AskUserQuestion` is left out because arko's `ask_user`
/// asks through the host.
pub const BUILT_IN_TOOLS: &[&str] = &[
    "Read",
    "Write",
    "Edit",
    "MultiEdit",
    "NotebookEdit",
    "Glob",
    "Grep",
    "Bash",
    "PowerShell",
    "Monitor",
    "TaskOutput",
    "TaskStop",
    "WebFetch",
    "WebSearch",
    "TodoWrite",
    "Agent",
    "Task",
    "Skill",
    "LSP",
    "ToolSearch",
];

/// The [built-in tools](BUILT_IN_TOOLS) that only read (files, the web, a
/// background command's output). A call to one that was running when its
/// task stopped needs no care, so the runtime doesn't wait for the task to
/// be saved before it runs (see
/// [`TaskSnapshotSink`](crate::snapshot::TaskSnapshotSink)).
pub const READ_ONLY_BUILT_IN_TOOLS: &[&str] = &[
    "Read",
    "Glob",
    "Grep",
    "WebFetch",
    "WebSearch",
    "TaskOutput",
    "LSP",
    "ToolSearch",
];

/// Built-in tools arko doesn't offer because they would bypass the host
/// (asking the user a question, or entering or leaving plan mode).
pub const UNSUPPORTED_BUILT_IN_TOOLS: &[&str] =
    &["AskUserQuestion", "ExitPlanMode", "EnterPlanMode"];

/// The reason in [`AgentEvent::ToolRejected`](crate::runtime::event::AgentEvent::ToolRejected)
/// for a call held while a compaction is due
/// ([`HandoverConfig::compact_in_claude_code`](crate::handover::HandoverConfig::compact_in_claude_code)).
/// The agent makes the call again after the compaction if it still needs it.
pub const HELD_FOR_COMPACTION: &str = "Held so that Claude Code can compact the conversation first. The agent can make the call again after.";

/// Whether `name` is a Claude Code built-in tool this crate knows.
pub fn is_built_in_tool(name: &str) -> bool {
    BUILT_IN_TOOLS.contains(&name) || UNSUPPORTED_BUILT_IN_TOOLS.contains(&name)
}

/// The input fields of a built-in tool that name a path, which the
/// workspace path policy checks.
pub fn built_in_path_parameters(name: &str) -> &'static [&'static str] {
    match name {
        "Read" | "Write" | "Edit" | "MultiEdit" => &["file_path"],
        "NotebookEdit" => &["notebook_path"],
        "Glob" | "Grep" => &["path"],
        _ => &[],
    }
}

/// Common sets of built-in tools, to add to `available_tool_names`.
pub struct ClaudeCodeTools;

impl ClaudeCodeTools {
    /// Tools for reading and searching files (`Read`, `Glob`, `Grep`).
    pub fn read_only() -> Vec<String> {
        names(&["Read", "Glob", "Grep"])
    }

    /// [`read_only`](Self::read_only), plus the file-editing tools `Edit`, `Write`,
    /// `NotebookEdit`.
    pub fn editing() -> Vec<String> {
        let mut tools = Self::read_only();
        tools.extend(names(&["Edit", "Write", "NotebookEdit"]));
        tools
    }

    /// Tools for running shell commands (`Bash` and `PowerShell`), with
    /// the tools for background commands.
    pub fn shell() -> Vec<String> {
        names(&["Bash", "PowerShell", "Monitor", "TaskOutput", "TaskStop"])
    }

    /// Tools for fetching and searching the web (`WebFetch`, `WebSearch`).
    pub fn web() -> Vec<String> {
        names(&["WebFetch", "WebSearch"])
    }

    /// Every built-in tool this crate knows ([`BUILT_IN_TOOLS`]).
    pub fn all() -> Vec<String> {
        names(BUILT_IN_TOOLS)
    }
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

/// How an agent's Claude Code session runs. See the [module docs](self).
/// Only for agents whose model is a Claude Code model.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ClaudeCodeSettings {
    /// The CLI to run. `claude` on the `PATH` when unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cli_path: Option<PathBuf>,
    /// Arguments before the CLI's own, for a CLI run through an interpreter
    /// (`cli_path` `node`, `cli_args` `["cli.js"]`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cli_args: Vec<String>,
    /// The user's settings files the session loads (`user`, `project`,
    /// `local`), with their `CLAUDE.md`, hooks, MCP servers and skills. Empty
    /// by default, so none are loaded and the agent behaves the same on any machine.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub setting_sources: Vec<String>,
    /// Replace Claude Code's system prompt with the agent's, instead of
    /// appending the agent's to it (the default). Claude Code's prompt
    /// explains its built-in tools. An agent without them can do without it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub replace_system_prompt: bool,
    /// Environment variables for the CLI.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    /// Commands the `Bash` and `PowerShell` tools run pass arko's terminal
    /// command guard (see [`CommandGuard`](crate::terminal::CommandGuard)).
    /// A command that would delete, move, overwrite or reformat a protected path
    /// (a root, the home directory, system directories) or a path outside the
    /// workspace is refused. This allows destructive commands outside the
    /// workspace. Protected paths stay refused.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub allow_commands_outside_workspace: bool,
    /// Paths outside the workspace that destructive commands may target.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub allowed_command_paths: Vec<PathBuf>,
    /// Turn the command guard off. Every command runs as written, and
    /// `command_rules` don't apply.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dangerously_allow_all_commands: bool,
    /// Programs and arguments the `Bash` and `PowerShell` tools may or may
    /// not run, using the guard's [`rules`](crate::terminal::CommandGuard::rules),
    /// such as read-only git only. Empty by default, with no rules.
    #[cfg(any(unix, windows))]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub command_rules: Vec<crate::terminal::CommandRule>,
    /// Whether the CLI's usage is billed per token. With `false` (the default),
    /// it's covered by a Claude subscription, so nothing is billed per call
    /// and budgets don't count it. With `true`, the CLI is billed per token (an
    /// API key, cloud credits, a host-managed provider), so each call's
    /// list-price estimate is its billed cost and counts against budgets.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub metered_billing: bool,
}

impl ClaudeCodeSettings {
    /// The command guard these settings describe.
    #[cfg(any(unix, windows))]
    pub fn command_guard(&self) -> crate::terminal::CommandGuard {
        crate::terminal::CommandGuard {
            allow_outside_workspace: self.allow_commands_outside_workspace,
            allowed_paths: self.allowed_command_paths.clone(),
            dangerously_allow_all_commands: self.dangerously_allow_all_commands,
            rules: self.command_rules.clone(),
            ..crate::terminal::CommandGuard::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helper_sets_are_known_built_ins() {
        for tool in ClaudeCodeTools::all()
            .into_iter()
            .chain(ClaudeCodeTools::editing())
            .chain(ClaudeCodeTools::shell())
            .chain(ClaudeCodeTools::web())
        {
            assert!(is_built_in_tool(&tool), "{tool}");
        }
        assert!(!is_built_in_tool("read_file"));
        assert_eq!(built_in_path_parameters("Edit"), ["file_path"]);
        assert!(built_in_path_parameters("Bash").is_empty());
    }

    #[test]
    fn settings_load_from_empty_json() {
        let settings: ClaudeCodeSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings, ClaudeCodeSettings::default());
        assert_eq!(serde_json::to_string(&settings).unwrap(), "{}");
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn command_rules_round_trip_and_reach_the_guard() {
        use crate::terminal::{CommandRule, RuleAction};

        // Settings saved before command rules existed load without them.
        let old: ClaudeCodeSettings =
            serde_json::from_str(r#"{"allow_commands_outside_workspace": true}"#).unwrap();
        assert!(old.command_rules.is_empty());
        assert!(old.command_guard().rules.is_empty());

        let settings = ClaudeCodeSettings {
            command_rules: vec![
                CommandRule::allow("git log *"),
                CommandRule::deny("cargo * publish *")
                    .within("crate")
                    .because("Publishing is the user's."),
            ],
            ..ClaudeCodeSettings::default()
        };
        let json = serde_json::to_value(&settings).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"command_rules": [
                {"action": "allow", "pattern": "git log *"},
                {
                    "action": "deny",
                    "pattern": "cargo * publish *",
                    "within": "crate",
                    "reason": "Publishing is the user's."
                },
            ]})
        );
        let loaded: ClaudeCodeSettings = serde_json::from_value(json).unwrap();
        assert_eq!(loaded, settings);
        assert_eq!(loaded.command_rules[1].action, RuleAction::Deny);
        assert_eq!(settings.command_guard().rules, settings.command_rules);
    }
}
