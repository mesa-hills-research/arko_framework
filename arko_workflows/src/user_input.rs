//! Optional human-in-the-loop routing for an agent's `ask_user` tool.

use async_trait::async_trait;

pub use arko_agents::questions::AskedQuestion;

/// Questions an agent asked, for the workflow's [`UserInputHandler`].
#[derive(Debug, Clone)]
pub struct UserInputRequest {
    pub workflow_run_id: uuid::Uuid,
    pub agent_run_id: uuid::Uuid,
    pub agent_name: String,
    /// The questions as text, with their ids, choices, and defaults
    /// ([`arko_agents::questions::questions_text`]).
    pub questions: String,
    /// The questions, each with its id in the agent's task (`q1`, `q2`, ...).
    pub asked: Vec<AskedQuestion>,
    /// The agent waits for the answer. Without it (an agent with
    /// [`async_questions`](arko_agents::AgentToolConfig::async_questions)
    /// that passed `wait: false`), the agent goes on, and the answers reach
    /// it later.
    pub wait: bool,
    /// Fires when a note, waking mail, or other context arrives for the run
    /// while [`UserInputHandler::respond`] waits (`wait` is true), so the
    /// handler can return and let the agent read it. Context that arrived
    /// before the wait started fires it at once. Never fires when `wait` is
    /// false.
    pub context_arrived: arko_agents::ContextSignal,
}

#[async_trait]
pub trait UserInputHandler: Send + Sync {
    /// Answers questions the agent waits for. The answer is the agent's
    /// next input. An agent with `async_questions` gets it as it is, so
    /// word it as a note
    /// ([`answer_note`](arko_agents::questions::answer_note)).
    async fn respond(&self, request: UserInputRequest) -> Result<String, String>;

    /// Answers questions the agent asked from inside a call (code that
    /// called `ask_user`) and waits for. The answer is the call's result,
    /// which the agent's code reads, so it is the answer itself, and the
    /// handler delivers it no other way. Dropped before it answers (the call
    /// was stopped), the questions stay open, and their answer reaches the
    /// agent as one given later does. The default answers with
    /// [`respond`](Self::respond).
    async fn respond_in_call(&self, request: UserInputRequest) -> Result<String, String> {
        self.respond(request).await
    }

    /// Handles questions in the background when the agent isn't waiting for
    /// an answer (`request.wait` is false). Like a subagent report, the
    /// answer goes to the agent's mailbox for delivery at the next turn
    /// boundary. If the run ended, the workflow sends
    /// [`NewsWaiting`](crate::subagents::SubagentEventKind::NewsWaiting) and
    /// delivers the answer when the host continues it. The default calls
    /// [`respond`](Self::respond).
    ///
    /// A host that shows questions and gathers answers over time returns
    /// `Ok(None)` and delivers each answer itself, as a note or the run's
    /// next message, worded with [`arko_agents::questions`]. It then says
    /// which questions are still open in
    /// [`open_questions`](Self::open_questions).
    async fn asked(&self, request: UserInputRequest) -> Result<Option<String>, String> {
        self.respond(request).await.map(Some)
    }

    /// Returns the open questions for `agent_run_id`. A fresh conversation
    /// restates them after handover, as does Claude Code after compaction.
    /// The default `None` uses the task's
    /// [`QuestionLog`](arko_agents::questions::QuestionLog). It tracks only
    /// answers received while the agent waited and questions the agent
    /// closed.
    ///
    /// A host can answer just some of the questions the agent waited for.
    /// After [`respond`](Self::respond), questions listed here remain open.
    /// Claude Code starts waiting only when the turn that asked the questions
    /// ends. It skips questions already omitted from the list by then,
    /// including those answered during the turn.
    fn open_questions(&self, agent_run_id: uuid::Uuid) -> Option<Vec<AskedQuestion>> {
        let _ = agent_run_id;
        None
    }

    /// The number of the first of `count` questions agent run
    /// `agent_run_id` (of agent `agent_name`) asks now. They are `q{n}`,
    /// `q{n + 1}`, ... A host that gives out the numbers itself, one ask at
    /// a time, sees every id once across its runs, even runs at the same
    /// time, so an answer can't reach another run's question. `None` (the
    /// default) numbers each task's questions on from its own count. Asked
    /// only for the runs whose questions the handler takes (not a subagent
    /// whose questions go to its lead).
    fn question_numbers(
        &self,
        agent_run_id: uuid::Uuid,
        agent_name: &str,
        count: u32,
    ) -> Option<u32> {
        let _ = (agent_run_id, agent_name, count);
        None
    }

    /// Agent run `agent_run_id` (of agent `agent_name`) asked `asked`
    /// (`wait` means it waits for the answer). Called as its runtime records
    /// them, before the agent goes on and before [`asked`](Self::asked) or
    /// [`respond`](Self::respond) hears of them, so that
    /// [`open_questions`](Self::open_questions) has them for a handover or a
    /// compaction that comes right after. The default does nothing.
    fn questions_recorded(
        &self,
        agent_run_id: uuid::Uuid,
        agent_name: &str,
        asked: &[AskedQuestion],
        wait: bool,
    ) {
        let _ = (agent_run_id, agent_name, asked, wait);
    }
}
