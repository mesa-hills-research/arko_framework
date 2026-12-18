//! The pass's model request, with its conversation and settings (to the refusal
//! fallback's model while one is pending), and the attempt that makes it.

use super::*;

const OAUTH_REFRESH_MARGIN_SECS: u64 = 5 * 60;

#[cfg(test)]
pub(super) type ScriptedStreamResult =
    Result<futures::stream::BoxStream<'static, Result<ai::StreamEvent, ai::Error>>, ai::Error>;

impl AgentLoop {
    /// Builds a native request's tool list with the configured tool choice
    /// and parallel-call setting. The default leaves the choice unset so the
    /// provider's `auto` makes tool use optional.
    /// [`AgentConfig::asks_one_tool_call_per_turn`] disables parallel calls
    /// where supported.
    ///
    /// Lists the agent's tools first. If `handover` is set, includes
    /// `handover_report` from the first request so the list stays the same
    /// when a report is due.
    pub(super) fn build_native_tool_config(
        &self,
        model: &ai::Model,
        configured: Option<&ai::ToolConfig>,
    ) -> ai::ToolConfig {
        let agent_config = &self.task.agent_config;
        let offered = |tool: Arc<dyn crate::tool::Tool>| {
            agent_config
                .offered_definition_of(tool.as_ref())
                .to_arko_ai_tool_definition()
        };
        let mut ai_tools = Vec::new();
        for name in &agent_config.tool_config.available_tool_names {
            if let Some(tool) = self.tool_registry.get(name) {
                ai_tools.push(offered(tool));
            }
        }
        if !agent_config
            .tool_config
            .available_tool_names
            .iter()
            .any(|n| n == COMPLETE_TASK_TOOL_NAME)
            && let Some(ct) = self.tool_registry.get(COMPLETE_TASK_TOOL_NAME)
        {
            ai_tools.push(offered(ct));
        }
        if self.offers_report_tool() {
            ai_tools.push(crate::handover::report_tool_definition().to_arko_ai_tool_definition());
        }

        let mut config = ai::ToolConfig::new(ai_tools);
        if let Some(configured) = configured {
            config.tool_choice = configured.tool_choice.clone();
            config.parallel_tool_calls = configured.parallel_tool_calls;
        }
        if agent_config.asks_one_tool_call_per_turn() {
            // Gemini can't turn parallel calls off, so its calls run one at a
            // time instead.
            config.parallel_tool_calls = model
                .supports_disabling_parallel_tool_calls()
                .then_some(false);
        }
        config
    }

    pub(super) fn build_generation_config(&self) -> ai::GenerationConfig {
        self.generation_config_for(
            &self.task.conversation.model,
            &self.task.agent_config.llm_config.generation_config,
        )
    }

    /// The request settings for `model`. They are `generation_config` with, in native
    /// mode, the agent's tools. An agent offered no tool at all sends no tool
    /// configuration (see [`offers_tools`](Self::offers_tools)).
    fn generation_config_for(
        &self,
        model: &ai::Model,
        generation_config: &ai::GenerationConfig,
    ) -> ai::GenerationConfig {
        let mut config = generation_config.clone();
        if self.is_native_mode() {
            let tools =
                self.build_native_tool_config(model, generation_config.tool_config.as_ref());
            config.tool_config = (!tools.tools.is_empty()).then_some(tools);
        }
        config
    }

    /// Whether the agent is offered any tool, meaning one of its tools the registry
    /// holds, or `complete_task`. An agent offered none (no tools, and a reply
    /// in text ends its task) makes requests without tools, and its system
    /// prompt says nothing about tools.
    pub(super) fn offers_tools(&self) -> bool {
        self.task
            .agent_config
            .tool_config
            .available_tool_names
            .iter()
            .any(|name| self.tool_registry.get(name).is_some())
            || self.tool_registry.get(COMPLETE_TASK_TOOL_NAME).is_some()
    }

    /// The conversation and settings of the next request, the task's, or
    /// after a refusal with [`AgentConfig::refusal_fallback`] set, the same
    /// conversation sent to the fallback model.
    pub(super) fn next_request(&mut self) -> (ai::Conversation, ai::GenerationConfig) {
        let fallback = self
            .task
            .agent_config
            .refusal_fallback
            .clone()
            .filter(|_| self.task.fallback_for.is_some());
        self.current_request_is_fallback = fallback.is_some();
        let mut conversation = self.task.conversation.clone();
        conversation.model = self.routed(&conversation.model);
        #[cfg(test)]
        self.requested_models.lock().unwrap().push(
            fallback
                .as_ref()
                .map_or(&conversation.model.id, |fallback| &fallback.model.id)
                .clone(),
        );
        match fallback {
            Some(fallback) => {
                let config =
                    self.generation_config_for(&fallback.model, &fallback.generation_config);
                // The configured model's reasoning replays to the fallback
                // under the same rule as the other way around.
                if !openai_reasoning_replays(&conversation.model, &fallback.model) {
                    for message in &mut conversation.messages {
                        if message.role == ai::Role::Assistant {
                            strip_openai_reasoning(message);
                        }
                    }
                }
                conversation.model = self.routed(&fallback.model);
                // The ChatGPT backend's turn-state token routes the configured
                // model's turn, and the fallback request starts its own.
                conversation.openai_turn_state = None;
                (as_sent(conversation, &config), config)
            }
            None => {
                let config = self.build_generation_config();
                (as_sent(conversation, &config), config)
            }
        }
    }

    /// `model` as the request being prepared sends it. An OpenAI model that
    /// names no route takes the request's route, the client's default when
    /// the request first needs one
    /// ([`LLMClient::openai_default_route`](ai::LLMClient::openai_default_route)).
    ///
    /// A request reads the default once, at its first step (sizing its tool
    /// results, say), and keeps that route through its credential refresh,
    /// its send, and every retry, which goes in a later pass, until its
    /// response is in ([`request_answered`](Self::request_answered)). A
    /// default changed meanwhile applies from the next request. The task's
    /// saved model keeps naming no route. Without a default when the request
    /// begins, the model stays unpinned, and the request fails before
    /// anything is sent.
    pub(super) fn routed(&self, model: &ai::Model) -> ai::Model {
        let mut model = model.clone();
        if model.provider == ai::Provider::OpenAI && model.openai_route.is_none() {
            let pinned = self.lock_routes().request;
            model.openai_route = pinned.or_else(|| {
                let route = self.llm_client.openai_default_route()?;
                Some(*self.lock_routes().request.get_or_insert(route))
            });
        }
        model
    }

    /// `model` as the request just answered went, for what belongs to that
    /// request after its response (the prompt cache of its calls).
    pub(super) fn answered_routed(&self, model: &ai::Model) -> ai::Model {
        let answered = self.lock_routes().answered;
        match answered {
            Some(route)
                if model.provider == ai::Provider::OpenAI && model.openai_route.is_none() =>
            {
                model.clone().with_openai_route(route)
            }
            _ => self.routed(model),
        }
    }

    /// The request being prepared got its response, so the next one reads
    /// the default route again.
    pub(super) fn request_answered(&self) {
        let mut routes = self.lock_routes();
        routes.answered = routes.request.take();
    }

    fn lock_routes(&self) -> std::sync::MutexGuard<'_, RequestRoutes> {
        self.openai_routes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// One attempt at a model request, counted, then run as
    /// [`run_llm_step`](Self::run_llm_step).
    #[cfg(test)]
    pub(super) async fn run_llm_attempt<T>(
        &mut self,
        operation: impl std::future::Future<Output = Result<T, ai::Error>>,
    ) -> Result<Option<T>, ArkoAgentsError> {
        self.count_llm_attempt();
        self.run_llm_step(operation).await
    }

    /// Counts an attempt at a model request, which its credential refresh
    /// and its stream's start share.
    fn count_llm_attempt(&mut self) {
        self.recovery.llm_interaction_attempts =
            self.recovery.llm_interaction_attempts.saturating_add(1);
    }

    /// Runs a step of an attempt at a model request (the credential refresh,
    /// or the request and its stream's start) under the error policy's
    /// recovery. `None` once a failure or a command ended the attempt. A
    /// request once sent runs until it completes or fails, or the host
    /// cancels or suspends the task. The elapsed recovery budget never cuts
    /// it off.
    pub(super) async fn run_llm_step<T>(
        &mut self,
        operation: impl std::future::Future<Output = Result<T, ai::Error>>,
    ) -> Result<Option<T>, ArkoAgentsError> {
        tokio::pin!(operation);
        loop {
            tokio::select! {
                biased;
                command = self.command_receiver.recv() => {
                    if self.handle_recovery_command(command).await? { return Ok(None); }
                }
                result = &mut operation => {
                    return match result {
                        Ok(value) => Ok(Some(value)),
                        Err(ai::Error::Refusal(refusal)) => {
                            self.handle_refusal(*refusal, ai::Message::new_assistant(""), None).await?;
                            Ok(None)
                        }
                        Err(error) => { self.handle_llm_error(error, None).await?; Ok(None) }
                    };
                }
            }
        }
    }

    /// The pass's model request (to the refusal fallback's model while one
    /// is pending), made under the error policy's recovery, and its stream.
    pub(super) async fn model_turn(&mut self) -> Result<ModelTurn, ArkoAgentsError> {
        let llm_client = Arc::clone(&self.llm_client);
        let (conversation, gen_config) = self.next_request();
        #[cfg(test)]
        self.trace.request(&conversation, &gen_config);
        let sizes = ai::RequestSizes::of_request(&conversation, &gen_config);
        // What this request's usage is compared with, to estimate the
        // next one (not for the refusal fallback's model).
        self.sent_request = (!self.current_request_is_fallback).then(|| RequestMark {
            messages: conversation.messages.len(),
            bytes: sizes.text_bytes(),
            image_tokens: sizes.image_tokens,
            conversation: self.task.conversation_usage_start,
        });
        // The credential refresh and the request are one attempt. The
        // request is announced, with its send time, once the refresh is done.
        self.count_llm_attempt();
        #[cfg(test)]
        let scripted_response = self.scripted_responses.get_mut().unwrap().pop_front();
        #[cfg(test)]
        let refreshes = scripted_response.is_none();
        #[cfg(not(test))]
        let refreshes = true;
        if refreshes && conversation.model.provider == ai::Provider::OpenAI {
            // A request that began without a default route fails as the client
            // would fail it, also if a route is added before it would be sent,
            // since nothing about it was sized for that route. Its retry
            // starts over.
            if conversation.model.openai_route.is_none() {
                let missing = std::future::ready(Err::<(), _>(ai::Error::MissingApiKey(
                    "OpenAI".to_string(),
                )));
                if self.run_llm_step(missing).await?.is_none() {
                    return Ok(ModelTurn::Ended(Flow::NextPass));
                }
            }
            // Decided under the credential lock, so tasks sharing a client
            // (or an auth.json) don't rotate twice. Only a model sent with the
            // ChatGPT login refreshes it.
            let refresh = llm_client.refresh_openai_oauth_token_if_expiring_for(
                &conversation.model,
                Duration::from_secs(OAUTH_REFRESH_MARGIN_SECS),
            );
            if self.run_llm_step(refresh).await?.is_none() {
                return Ok(ModelTurn::Ended(Flow::NextPass));
            }
        }
        // The provider uses the cache as it reads the request.
        let sent_at = chrono::Utc::now();
        let sent_instant = tokio::time::Instant::now();
        self.emit_event(AgentEvent::ModelRequestStarted {
            model: conversation.model.id.clone(),
            subagent: None,
            sizes: Some(sizes),
            bytes_per_token: self.bytes_per_token,
            sent_at: Some(sent_at),
        })
        .await?;
        let request = async move {
            #[cfg(test)]
            if let Some(response) = scripted_response {
                return response;
            }
            llm_client.generate_stream(&conversation, gen_config).await
        };
        let Some(response_stream) = self.run_llm_step(request).await? else {
            return Ok(ModelTurn::Ended(Flow::NextPass));
        };
        self.request_sent_at =
            (!self.current_request_is_fallback).then_some((sent_at, sent_instant));
        // The provider accepted the request. The elapsed budget stops
        // counting while the response runs, however long that is, and
        // resumes if it fails (the waits between attempts still count,
        // so failures that keep coming stay bounded).
        self.pause_ordinary_recovery_clock();
        self.stream_response(response_stream).await
    }
}

/// `conversation` as a request with `config` sends it. A request that
/// offers no tools (an agent switched to a chat, say) sends its earlier
/// tool calls and results as text (`arko_ai::Conversation::tool_history_as_text`).
fn as_sent(mut conversation: ai::Conversation, config: &ai::GenerationConfig) -> ai::Conversation {
    // A fallback model or a resumed task may take fewer inputs. Keep the
    // original recording in history for a later request that can use it.
    for message in &mut conversation.messages {
        for part in &mut message.content {
            let (ai::Content::Audio(file) | ai::Content::Video(file)) = part else {
                continue;
            };
            let reason = conversation.model.check_attachment(file).err().or_else(|| {
                conversation
                    .model
                    .check_recording_route(
                        file.recording_kind()?,
                        false,
                        config.offered_tools().is_some(),
                    )
                    .err()
            });
            if let Some(reason) = reason {
                *part = ai::Content::Text(format!("[Recording left out because {reason}]"));
            }
        }
    }
    if config.offered_tools().is_some() {
        return conversation;
    }
    // In place, as the conversation is already the request's own copy.
    conversation.into_tool_history_as_text()
}

/// The OpenAI routes the requests of an agent loop pinned for models that
/// name none.
#[derive(Default)]
pub(super) struct RequestRoutes {
    /// The route of the request being prepared or retried.
    request: Option<ai::OpenAIRoute>,
    /// The route of the request answered last.
    answered: Option<ai::OpenAIRoute>,
}
