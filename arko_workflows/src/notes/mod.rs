//! Operator notes guide agents during a workflow without changing their
//! configuration. Post a [`Note`] with
//! [`Workflow::post_note`](crate::Workflow::post_note) or use a
//! [`NotesHandle`] from any task.
//!
//! Active agents receive new notes at the next safe turn boundary in
//! `# Workflow context update`. Each update delivers the oldest notes first,
//! up to [`PROMPT_MAX_NOTES`] and about [`PROMPT_MAX_BYTES`]. The rest arrive
//! at later turn boundaries.
//!
//! - Standing notes ([`NoteKind::Standing`], the default) also appear in the
//!   initial prompt of every later run in their audience. The newest come
//!   first up to the prompt limit. They appear again after handover and after
//!   Claude Code compacts the conversation.
//! - A one-time note ([`NoteKind::Once`]) reaches each run in its audience
//!   that has already started when the note is posted. Each receives it once.
//!
//! Each note is labelled with its source ([`NoteSource`]) and delivered in
//! the user role as a refinement of the task. It doesn't change a role's
//! rules. The audience ([`NoteAudience`]) names agents by registration name.
//! Completion verifiers' reviews, and the agents set with
//! [`WorkflowBuilder::notes_by_name_only`](crate::WorkflowBuilder::notes_by_name_only),
//! get a note only when it names them.
//!
//! Notes are kept in checkpoints, so they survive a resume, and each is
//! logged once when it is posted. Agents can't post notes. The notes are
//! written only through this API, and through the opt-in
//! [control folder](control) the host enables.

pub mod control;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Weak};

use chrono::{DateTime, Utc};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::context::SharedContext;
use crate::error::WorkflowError;
use crate::persistence::PersistenceManager;
use arko_ai::image_store::ImageStore as _;

/// The longest note accepted is 16 KiB, in bytes of its trimmed text. A note
/// that is really a document belongs in a file or a memory tier.
pub const MAX_NOTE_BYTES: usize = 16 * 1024;

/// The maximum number of notes per prompt or context update. Prompts show the
/// newest standing notes and omit older ones. Updates deliver the oldest new
/// notes first and defer overflow to the next turn boundary.
pub const PROMPT_MAX_NOTES: usize = 20;

/// About this many bytes of notes are shown in a prompt or a context update,
/// as [`PROMPT_MAX_NOTES`] says. No further note is added once it would pass
/// this. The first note is always shown in full.
pub const PROMPT_MAX_BYTES: usize = 16 * 1024;

/// Who receives a note. Names are registration names, as in
/// [`MessagingPolicy`](crate::messaging::MessagingPolicy). Completion
/// verifiers' reviews, and the agents set with
/// [`WorkflowBuilder::notes_by_name_only`](crate::WorkflowBuilder::notes_by_name_only),
/// receive a note only when [`Only`](Self::Only) names them. An agent never
/// receives a note it is the source of ([`NoteSource::Agent`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteAudience {
    /// Every agent (the default).
    #[default]
    All,
    /// Only these agents.
    Only(BTreeSet<String>),
    /// Every agent except these.
    Except(BTreeSet<String>),
}

/// How long a note applies.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteKind {
    /// Delivered to the running runs of its audience, and shown in the
    /// initial prompt of every later run (the default).
    #[default]
    Standing,
    /// Delivered once to each run of its audience that has started when it
    /// is posted, reaching a running run at its next turn boundary, one that isn't
    /// running when it is continued, resumed, or recovered. Later runs don't
    /// get it.
    Once,
}

/// Who wrote a note, as the agents are told. The host sets it. Agents can't
/// post notes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteSource {
    /// The person running the workflow (the default).
    #[default]
    Operator,
    /// The program running the workflow.
    Host,
    /// An agent, such as an observer reviewing the run. Its note is shown as
    /// that agent's, and it doesn't receive the note itself. The name need
    /// not be a registered agent's.
    Agent(String),
}

/// A note for a workflow's agents. `Note::new(text)` is a standing note
/// from the operator to every agent.
///
/// In JSON, only `text` is required. `{"text": "…", "audience": "all" |
/// {"only": ["a"]} | {"except": ["b"]}, "kind": "standing" | "once",
/// "source": "operator" | "host" | {"agent": "observer"}}`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    /// The note, trimmed when posted. At most [`MAX_NOTE_BYTES`].
    pub text: String,
    #[serde(default)]
    pub audience: NoteAudience,
    #[serde(default)]
    pub kind: NoteKind,
    #[serde(default)]
    pub source: NoteSource,
    /// Images that go with the note, after the text of the context update
    /// that gives it, each after a label naming the note. Only a one-time
    /// note ([`NoteKind::Once`]) may carry images, and only to agents whose
    /// models can be sent them ([`arko_ai::Model::sendable_image`], which
    /// shrinks one over a model's limits when it is given). With images,
    /// the text may be empty. During a turn, a Claude Code agent gets the
    /// note's text at once and its images with its next input. An image
    /// that can't be read or sent when the note is given is left out, and
    /// the note's item in the update says so. Once the note is posted, the
    /// workflow keeps the images apart from the notes, and
    /// [`PostedNote::images`] names them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<arko_ai::Image>,
    /// For this one agent run only (a one-time note, see
    /// [`for_run`](Self::for_run)). Its audience still names the agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<Uuid>,
}

impl Note {
    /// A standing note from the operator to every agent.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    /// For these agents only.
    pub fn to<I, S>(mut self, agents: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.audience = NoteAudience::Only(agents.into_iter().map(Into::into).collect());
        self
    }

    /// For every agent except these.
    pub fn except<I, S>(mut self, agents: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.audience = NoteAudience::Except(agents.into_iter().map(Into::into).collect());
        self
    }

    /// A one-time note ([`NoteKind::Once`]).
    pub fn once(mut self) -> Self {
        self.kind = NoteKind::Once;
        self
    }

    /// A one-time note for agent run `run` only, such as an answer meant
    /// for one conversation of an agent that has several. The run gets it
    /// at its next turn boundary, or when it is continued, even if it
    /// wasn't running when the note was posted, and
    /// [`Workflow::skip_one_time_notes`](crate::Workflow::skip_one_time_notes)
    /// doesn't keep it from the run. Other runs never get it.
    /// [`Workflow::notes_given`](crate::Workflow::notes_given) at or past
    /// its number says the run was given it.
    pub fn for_run(mut self, run: Uuid) -> Self {
        self.kind = NoteKind::Once;
        self.run = Some(run);
        self
    }

    /// Who wrote it (default [`NoteSource::Operator`]).
    pub fn source(mut self, source: NoteSource) -> Self {
        self.source = source;
        self
    }

    /// With `images`, as the note's `images` field describes.
    pub fn images(mut self, images: impl IntoIterator<Item = arko_ai::Image>) -> Self {
        self.images = images.into_iter().collect();
        self
    }
}

/// A note as posted, with its identity, its place in the run's order, and when it
/// was posted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostedNote {
    /// Stable identity assigned when posted, or taken from the control folder entry.
    pub id: Uuid,
    /// The note's number in the run, from 1, in the order notes were posted.
    pub seq: u64,
    /// When it was posted, or written to the control folder.
    pub posted_at: DateTime<Utc>,
    /// The note as posted, without its images (`note.images` is empty).
    pub note: Note,
    /// The note's images, kept apart from the notes, so that the notes stay
    /// small however many images they carry. Checkpoints and the event log
    /// name them. [`Workflow::note_image`](crate::Workflow::note_image)
    /// reads one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<NoteImage>,
}

/// An image of a posted note ([`PostedNote::images`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteImage {
    Recording(arko_ai::Recording),
    /// An image at a URL.
    Url(String),
    /// An image the workflow keeps by name, `<SHA-256 of its bytes>.<type>`.
    /// A persisted run keeps it in a file of that name in its directory's
    /// `images` folder, written when the note is posted. A run that isn't
    /// persisted keeps it in memory.
    Stored {
        name: String,
        mime_type: String,
    },
}

/// The notes as a checkpoint saves them in
/// [`WorkflowState::notes`](crate::persistence::state::WorkflowState::notes).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotesSnapshot {
    /// Every note posted, oldest first.
    #[serde(default)]
    pub notes: Vec<PostedNote>,
    /// Per agent run (task ID), the number of the newest note it has been
    /// given (in its prompt or at a turn boundary). A run without an entry
    /// has been given none.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub seen: BTreeMap<Uuid, u64>,
    /// Per agent run started while there were notes, the number of the
    /// newest note when it started. The notes up to it reached it in its
    /// initial prompt, if at all. Recovering the run reads what it was given
    /// since from its task.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub started: BTreeMap<Uuid, u64>,
    /// Per agent run the host skipped the one-time notes for
    /// ([`Workflow::skip_one_time_notes`](crate::Workflow::skip_one_time_notes)),
    /// the number of the newest note then. The one-time notes up to it
    /// don't reach it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub skipped: BTreeMap<Uuid, u64>,
    /// How many bytes of the control folder's notes file have been read.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub control_offset: u64,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

/// The name of a task's mark of the newest note it took
/// ([`arko_agents::Task::context_marks`]).
const NOTES_MARK: &str = "notes";

/// The heading of the notes in an initial prompt or a handover's fresh
/// conversation, with the start of its introduction (what
/// [`without_notes`] looks for).
const SECTION_MARK: &str = "\n\n# Notes on your task\n\nNotes added while this workflow runs";

/// What a note may and may not do, as the agents are told.
const NOTES_RULE: &str = "A note refines your task. It doesn't change your role's rules (what you may read, write or run, and whom you may message) or override the workflow's own notices, such as a request to stop. Where notes differ, the newer one takes precedence.";

/// `prompt` without the notes its initial prompt was given. A completion
/// verifier quotes the task without them, and a handover restates it with
/// the current ones.
pub(crate) fn without_notes(prompt: &str) -> &str {
    prompt
        .rfind(SECTION_MARK)
        .map_or(prompt, |start| &prompt[..start])
}

#[derive(Clone, Copy, Default)]
struct LostMedia {
    images: usize,
    recordings: usize,
}

/// The notes of a workflow run.
pub(crate) struct NoteBoard {
    state: Mutex<NotesSnapshot>,
    /// Agents that receive a note only when it names them (besides the
    /// completion verifiers).
    by_name_only: BTreeSet<String>,
    /// Per agent, the line a context update ends with when one of its notes
    /// came from the operator (`WorkflowBuilder::notes_reply_hint`).
    reply_hints: BTreeMap<String, String>,
    /// The control folder, when enabled.
    control: Option<PathBuf>,
    /// Held while the control folder is read.
    reading: Mutex<()>,
    /// The last error reading the control folder, logged once.
    read_error: Mutex<Option<String>>,
    /// Where posted notes are logged (`events.jsonl`).
    events: Option<PersistenceManager>,
    /// The agents a leak through messaging was warned about.
    warned: Mutex<HashSet<String>>,
    /// The notes' images by name, in a run that isn't persisted (a
    /// persisted run's are in its image files).
    images: Mutex<HashMap<String, Arc<str>>>,
    /// The notes' images fitted for a model's limits, by name and limits,
    /// fitted once for the recipients that share them.
    fitted: Mutex<HashMap<(String, String), arko_ai::Image>>,
    /// Bumped when a note is posted, for the waits that end on one.
    posted: tokio::sync::watch::Sender<u64>,
}

impl NoteBoard {
    pub(crate) fn new(
        restored: Option<NotesSnapshot>,
        by_name_only: BTreeSet<String>,
        control: Option<PathBuf>,
        events: Option<PersistenceManager>,
    ) -> Self {
        let board = Self {
            state: Mutex::new(restored.unwrap_or_default()),
            by_name_only,
            reply_hints: BTreeMap::new(),
            control,
            reading: Mutex::new(()),
            read_error: Mutex::new(None),
            events,
            warned: Mutex::new(HashSet::new()),
            images: Mutex::new(HashMap::new()),
            fitted: Mutex::new(HashMap::new()),
            posted: tokio::sync::watch::Sender::new(0),
        };
        // A checkpoint written before the images were kept apart holds them
        // in the notes.
        let mut state = board.state.lock();
        for posted in &mut state.notes {
            if posted.note.images.is_empty() {
                continue;
            }
            match board.keep_images(&mut posted.note) {
                Ok(images) => posted.images.extend(images),
                Err(error) => log::warn!(
                    "The images of note {} could not be kept, so its recipients won't see them: {error}",
                    posted.seq
                ),
            }
        }
        drop(state);
        board
    }

    /// The line each agent's context updates end with when one of the notes
    /// in them is the operator's (`WorkflowBuilder::notes_reply_hint`).
    pub(crate) fn with_reply_hints(mut self, hints: BTreeMap<String, String>) -> Self {
        self.reply_hints = hints;
        self
    }

    /// Takes `note`'s images and keeps them in the run's image files, or in
    /// memory for a run that isn't persisted.
    fn keep_images(&self, note: &mut Note) -> Result<Vec<NoteImage>, String> {
        std::mem::take(&mut note.images)
            .into_iter()
            .map(|image| match image {
                arko_ai::Image::Recording(file) => Ok(NoteImage::Recording(file)),
                arko_ai::Image::Url(url) => Ok(NoteImage::Url(url)),
                arko_ai::Image::Base64 { data, mime_type } => {
                    let name = match &self.events {
                        Some(persistence) => persistence.images().save(&data, &mime_type)?,
                        None => {
                            let (name, _) =
                                crate::persistence::images::image_file(&data, &mime_type);
                            self.images.lock().insert(name.clone(), data);
                            name
                        }
                    };
                    Ok(NoteImage::Stored { name, mime_type })
                }
            })
            .collect()
    }

    /// Note image `image`.
    pub(crate) fn image(&self, image: &NoteImage) -> Result<arko_ai::Image, String> {
        let (name, mime_type) = match image {
            NoteImage::Recording(file) if !file.is_available() => {
                return Err("The recording file is missing.".into());
            }
            NoteImage::Recording(file) => return Ok(arko_ai::Image::Recording(file.clone())),
            NoteImage::Url(url) => return Ok(arko_ai::Image::Url(url.clone())),
            NoteImage::Stored { name, mime_type } => (name, mime_type),
        };
        let data = match (self.images.lock().get(name).cloned(), &self.events) {
            (Some(data), _) => data,
            (None, Some(persistence)) => persistence.images().load(name, mime_type)?.into(),
            (None, None) => return Err(format!("this run doesn't keep an image named {name}")),
        };
        Ok(arko_ai::Image::Base64 {
            data,
            mime_type: mime_type.clone(),
        })
    }

    /// The images of `notes` (each note's number and images), each labelled
    /// with its note, fitted to what `model` takes
    /// ([`arko_ai::Model::sendable_image`]), and by note number how many
    /// can't be given. An image that can't be read or sent is left out, with
    /// a warning.
    fn context_images(
        &self,
        notes: &[(u64, Vec<NoteImage>)],
        model: Option<&arko_ai::Model>,
    ) -> (Vec<arko_agents::ContextImage>, HashMap<u64, LostMedia>) {
        let mut images = Vec::new();
        let mut lost = HashMap::new();
        for (seq, note_images) in notes {
            for (index, image) in note_images.iter().enumerate() {
                let label = if matches!(image, NoteImage::Recording(_)) {
                    format!("Recording {} of note {seq}:", index + 1)
                } else if note_images.len() == 1 {
                    format!("The image of note {seq}:")
                } else {
                    format!("Image {} of note {seq}:", index + 1)
                };
                let sendable = match (model, image) {
                    (Some(model), NoteImage::Stored { name, .. }) => {
                        let key = (name.clone(), format!("{:?}", model.image_limits()));
                        let fitted = self.fitted.lock().get(&key).cloned();
                        match fitted {
                            Some(image) => model.image_refusal(&image).map_or(Ok(image), Err),
                            None => self.image(image).and_then(|image| {
                                let image = model.sendable_image(&image)?.unwrap_or(image);
                                self.fitted.lock().insert(key, image.clone());
                                Ok(image)
                            }),
                        }
                    }
                    (Some(model), NoteImage::Recording(_)) => self.image(image).and_then(|media| {
                        model.check_attachment(&media)?;
                        Ok(media)
                    }),
                    (Some(model), NoteImage::Url(_)) => self
                        .image(image)
                        .and_then(|image| Ok(model.sendable_image(&image)?.unwrap_or(image))),
                    (None, _) => self.image(image),
                };
                match sendable {
                    Ok(image) => images.push(arko_agents::ContextImage::new(label, image)),
                    Err(error) => {
                        let missing = lost.entry(*seq).or_insert_with(LostMedia::default);
                        if matches!(image, NoteImage::Recording(_)) {
                            missing.recordings += 1;
                        } else {
                            missing.images += 1;
                        }
                        log::warn!("Couldn't send an attachment of note {seq}. {error}");
                    }
                }
            }
        }
        (images, lost)
    }

    /// Changes when a note is posted.
    pub(crate) fn watch(&self) -> tokio::sync::watch::Receiver<u64> {
        self.posted.subscribe()
    }

    /// The number of the newest note run `task_id` has been given (in its
    /// prompt or at a turn boundary). 0 when it has been given none.
    pub(crate) fn given(&self, task_id: Uuid) -> u64 {
        self.state.lock().seen.get(&task_id).copied().unwrap_or(0)
    }

    /// Whether run `task_id` of `agent` (`review` for a completion
    /// verifier's review) receives a note it hasn't been given, which its
    /// next update gives ([`update_with_seqs`](Self::update_with_seqs)).
    /// Asking changes nothing.
    pub(crate) fn has_update(&self, agent: &str, task_id: Uuid, review: bool) -> bool {
        let state = self.state.lock();
        let seen = state.seen.get(&task_id).copied().unwrap_or(0);
        state.notes.iter().any(|posted| {
            posted.seq > seen
                && self.receives(&posted.note, agent, review)
                && for_run(&posted.note, task_id)
                && !skipped(&state, task_id, posted)
        })
    }

    /// The one-time notes posted so far don't reach run `task_id`. See
    /// [`Workflow::skip_one_time_notes`](crate::Workflow::skip_one_time_notes).
    pub(crate) fn skip_one_time(&self, ctx: &SharedContext, task_id: Uuid) {
        self.poll(ctx);
        let mut state = self.state.lock();
        if let Some(newest) = state.notes.last().map(|posted| posted.seq) {
            state.skipped.insert(task_id, newest);
        }
    }

    /// The state a checkpoint saves. `None` while there is nothing to save.
    pub(crate) fn snapshot(&self) -> Option<NotesSnapshot> {
        let state = self.state.lock();
        (*state != NotesSnapshot::default()).then(|| state.clone())
    }

    /// The note posted under `id`, if any, after reading the control folder.
    fn posted_as(&self, ctx: &SharedContext, id: Uuid) -> Option<PostedNote> {
        self.poll(ctx);
        let state = self.state.lock();
        state.notes.iter().find(|posted| posted.id == id).cloned()
    }

    /// Every note posted, oldest first, after reading the control folder.
    pub(crate) fn notes(&self, ctx: &SharedContext) -> Vec<PostedNote> {
        self.poll(ctx);
        self.state.lock().notes.clone()
    }

    /// Posts `note`, checking it, numbering it, and logging it. With `id`, the note
    /// posted under that id already, if any, is returned instead.
    pub(crate) fn post(
        &self,
        ctx: &SharedContext,
        note: Note,
        id: Option<Uuid>,
    ) -> Result<PostedNote, WorkflowError> {
        if let Some(posted) = id.and_then(|id| self.posted_as(ctx, id)) {
            return Ok(posted);
        }
        let (mut note, recipients) = self.check(ctx, note)?;
        let images = self.keep_images(&mut note).map_err(|error| {
            WorkflowError::Persistence(format!("could not keep the note's images: {error}"))
        })?;
        let posted = {
            let mut state = self.state.lock();
            // (Checked again under the lock, so two posts of one id insert once.)
            if let Some(posted) =
                id.and_then(|id| state.notes.iter().find(|posted| posted.id == id))
            {
                return Ok(posted.clone());
            }
            insert(&mut state, note, images, id, None)
        };
        self.announce(ctx, &posted, &recipients);
        self.posted
            .send_modify(|count| *count = count.wrapping_add(1));
        Ok(posted)
    }

    /// Builds the notes section of the initial prompt for run `task_id` of
    /// `agent` (`review` for a completion verifier's review). Lists standing
    /// notes for the run up to the limits, newest first. Returns the section
    /// and the IDs of the notes shown, both empty if there are none. The task
    /// saves these IDs with the prompt. All notes to date then count as
    /// delivered to this run.
    pub(crate) fn initial_section(
        &self,
        ctx: &SharedContext,
        agent: &str,
        task_id: Uuid,
        review: bool,
    ) -> (String, Vec<String>) {
        self.poll(ctx);
        let mut state = self.state.lock();
        let Some(newest) = state.notes.last().map(|note| note.seq) else {
            return (String::new(), Vec::new());
        };
        state.seen.insert(task_id, newest);
        state.started.insert(task_id, newest);
        let notes = state
            .notes
            .iter()
            .rev()
            .filter(|posted| {
                posted.note.kind == NoteKind::Standing && self.receives(&posted.note, agent, review)
            })
            .collect::<Vec<_>>();
        (section(&notes), shown_ids(&notes))
    }

    /// Builds the notes and IDs for `agent` after a handover of `task` or
    /// Claude Code compaction. Includes standing notes addressed to the agent
    /// that the task records as fully delivered. As in an initial prompt, the
    /// newest come first up to the limit. The handover report covers one-time
    /// notes already received.
    ///
    /// Pending notes, including partially delivered ones, go with the next
    /// input. New notes posted during the report arrive in the context update
    /// before the first request. The limit therefore neither drops nor
    /// duplicates those notes.
    pub(crate) fn handover_section(
        &self,
        agent: &str,
        task: &arko_agents::Task,
        review: bool,
    ) -> (String, Vec<String>) {
        let standing = {
            let state = self.state.lock();
            state
                .notes
                .iter()
                .rev()
                .filter(|posted| {
                    posted.note.kind == NoteKind::Standing
                        && self.receives(&posted.note, agent, review)
                })
                .cloned()
                .collect::<Vec<_>>()
        };
        // Searched outside the lock (a conversation can be long).
        let notes = standing
            .iter()
            .filter(|posted| recorded(task, posted))
            .collect::<Vec<_>>();
        (section(&notes), shown_ids(&notes))
    }

    /// Builds the next turn's update for `task_id` of `agent`. `review`
    /// indicates a completion verifier's review. Includes undelivered notes
    /// in order from oldest to newest up to [`PROMPT_MAX_NOTES`] and
    /// [`PROMPT_MAX_BYTES`]. Only those shown count as delivered. The rest
    /// wait for the next turn boundary.
    ///
    /// Returns the note numbers and images labelled by note. Operator notes
    /// and other notes each get their own update text. The operator text can
    /// be empty. Returns `None` if there are no notes.
    pub(crate) fn update_with_seqs(
        &self,
        ctx: &SharedContext,
        agent: &str,
        task_id: Uuid,
        review: bool,
    ) -> Option<NotesUpdate> {
        self.poll(ctx);
        let mut state = self.state.lock();
        let newest = state.notes.last()?.seq;
        let seen = state.seen.get(&task_id).copied().unwrap_or(0);
        if seen >= newest {
            return None;
        }
        let notes = state
            .notes
            .iter()
            .filter(|posted| {
                posted.seq > seen
                    && self.receives(&posted.note, agent, review)
                    && for_run(&posted.note, task_id)
                    && !skipped(&state, task_id, posted)
            })
            .collect::<Vec<_>>();
        let shown = fitting(&notes);
        let given = match notes.get(shown) {
            // The newest shown, so the notes after it wait for the next update.
            Some(_) => notes[shown - 1].seq,
            None => newest,
        };
        let taken = (!notes.is_empty()).then(|| {
            let more = notes.len() - shown;
            let taken = notes[..shown]
                .iter()
                .map(|posted| (*posted).clone())
                .collect::<Vec<_>>();
            (taken, more)
        });
        state.seen.insert(task_id, given);
        drop(state);
        // Read outside the lock because an image may come from its file. The text
        // follows, since it says which images can't be given.
        taken.map(|(taken, more)| {
            let with_images = taken
                .iter()
                .filter(|posted| !posted.images.is_empty())
                .map(|posted| (posted.seq, posted.images.clone()))
                .collect::<Vec<_>>();
            // Fitted to the run's model, which may not be its agent's.
            let model = if with_images.is_empty() {
                None
            } else {
                ctx.run_llm_config(agent, task_id)
                    .map(|config| config.model)
            };
            let (images, lost) = self.context_images(&with_images, model.as_ref());
            let (operator, others): (Vec<_>, Vec<_>) = taken
                .iter()
                .partition(|posted| posted.note.source == NoteSource::Operator);
            let operator_seqs = operator.iter().map(|posted| posted.seq).collect();
            let other_seqs = others.iter().map(|posted| posted.seq).collect();
            // The count of notes that follow and the host's reply hint end
            // the operator's update, which comes last, or the only one.
            let (others, operator) = if operator.is_empty() {
                (update(&others, more, &lost, None, true), String::new())
            } else {
                // Once per update, after the notes. The rule of notes is in
                // the first of the two updates.
                let hint = self.reply_hints.get(agent).map(String::as_str);
                let others = if others.is_empty() {
                    String::new()
                } else {
                    update(&others, 0, &lost, None, true)
                };
                let rule = others.is_empty();
                (others, update(&operator, more, &lost, hint, rule))
            };
            NotesUpdate {
                others,
                operator,
                other_seqs,
                operator_seqs,
                given,
                images,
            }
        })
    }

    /// Run `task` of `agent` is recovered from its task as last saved (after
    /// a crash, or aborted after the grace period), which may lack notes it
    /// was given after that save. Like a message, every note it receives
    /// that the task doesn't hold is given again, at its next turn boundary.
    /// The task's mark of the notes it took ([`NOTES_MARK`]), saved with it
    /// and kept through handovers and compactions, says which it holds.
    /// `review` as the run is launched with (see [`WithNotes::review`]).
    pub(crate) fn recovered(&self, agent: &str, task: &arko_agents::Task, review: bool) {
        if let Some(mark) = task.context_marks.get(NOTES_MARK) {
            let mut state = self.state.lock();
            let held = state.started.get(&task.id).copied().unwrap_or(0).max(*mark);
            if state.seen.get(&task.id).is_some_and(|seen| *seen > held) {
                state.seen.insert(task.id, held);
            }
            return;
        }
        // A task without the mark (saved before tasks kept it, or cut back)
        // holds what its conversation holds.
        self.held_in_conversation(agent, task, review);
    }

    /// [`recovered`](Self::recovered) by the notes `task` holds, in its
    /// conversation or pending. It was given every note up to the first one
    /// it lacks. A note it holds after one it lacks doesn't count, since the
    /// one it lacks would never come again.
    fn held_in_conversation(&self, agent: &str, task: &arko_agents::Task, review: bool) {
        let (started, given) = {
            let state = self.state.lock();
            let started = state.started.get(&task.id).copied().unwrap_or(0);
            let given = state
                .notes
                .iter()
                .filter(|posted| {
                    posted.seq > started
                        && self.receives(&posted.note, agent, review)
                        && for_run(&posted.note, task.id)
                })
                .cloned()
                .collect::<Vec<_>>();
            (started, given)
        };
        // Searched outside the lock (a conversation can be long).
        let held = given
            .iter()
            .take_while(|posted| holds(task, posted))
            .last()
            .map_or(started, |posted| posted.seq);
        let mut state = self.state.lock();
        if state.seen.get(&task.id).is_some_and(|seen| *seen > held) {
            state.seen.insert(task.id, held);
        }
    }

    /// Restores notes after a cut to `task` of `agent` (`Task::cut_back`). As
    /// on recovery, notes in removed messages return at the next turn
    /// boundary. One-time notes go with the messages removed (for example,
    /// input from the user during the run). Undelivered one-time notes still
    /// reach the agent.
    pub(crate) fn cut_back(&self, agent: &str, task: &arko_agents::Task, review: bool) {
        let given = self.given(task.id);
        self.recovered(agent, task, review);
        if given > 0 {
            let mut state = self.state.lock();
            let skipped = state.skipped.entry(task.id).or_insert(0);
            *skipped = (*skipped).max(given);
        }
    }

    /// Run `task_id` joined the workflow with a conversation of its own (a
    /// branch, `Workflow::import_agent_run`). It counts as given every note
    /// posted so far, as a run started now does, and gets the later ones.
    pub(crate) fn adopted(&self, ctx: &SharedContext, task_id: Uuid) {
        self.poll(ctx);
        let mut state = self.state.lock();
        if let Some(newest) = state.notes.last().map(|posted| posted.seq) {
            state.seen.insert(task_id, newest);
            state.started.insert(task_id, newest);
        }
    }

    /// Whether a run of `agent` receives `note`. `review` for a completion
    /// verifier's review.
    fn receives(&self, note: &Note, agent: &str, review: bool) -> bool {
        if matches!(&note.source, NoteSource::Agent(source) if source == agent) {
            return false;
        }
        match &note.audience {
            NoteAudience::Only(agents) => agents.contains(agent),
            NoteAudience::All => !self.named_only(agent, review),
            NoteAudience::Except(agents) => {
                !agents.contains(agent) && !self.named_only(agent, review)
            }
        }
    }

    /// Checks whether a note must name `agent` for this run to receive it.
    /// This applies to agents configured with `notes_by_name_only` and to a
    /// completion verifier's `review`, but not to an ordinary delegation to
    /// the same verifier.
    fn named_only(&self, agent: &str, review: bool) -> bool {
        review || self.by_name_only.contains(agent)
    }

    /// Whether `agent` receives `note` in the runs it is posted for, as
    /// posting checks and logs it. A completion verifier counts as
    /// reviewing (it runs as one).
    fn receives_as_posted(&self, ctx: &SharedContext, note: &Note, agent: &str) -> bool {
        self.receives(
            note,
            agent,
            crate::workflow::engine::is_verifier_agent(ctx, agent),
        )
    }

    /// `note` with its text trimmed, and the agents that receive it, sorted.
    /// An error for a note that can't be posted.
    fn check(
        &self,
        ctx: &SharedContext,
        mut note: Note,
    ) -> Result<(Note, Vec<String>), WorkflowError> {
        note.text = if note.images.is_empty() || !note.text.trim().is_empty() {
            checked_text(&note.text).map_err(WorkflowError::BuilderInvalid)?
        } else {
            String::new()
        };
        if !note.images.is_empty() && note.kind != NoteKind::Once {
            return Err(WorkflowError::BuilderInvalid(
                "only a one-time note (Note::once) may carry images. A standing note is shown in every later run's prompt".to_string(),
            ));
        }
        if let NoteSource::Agent(name) = &note.source {
            if name.trim().is_empty() {
                return Err(WorkflowError::BuilderInvalid(
                    "a note's source agent has no name".to_string(),
                ));
            }
            if name.chars().any(is_break_or_control) {
                return Err(WorkflowError::BuilderInvalid(format!(
                    "a note's source agent name {name:?} has a line break or a control character"
                )));
            }
        }
        if note.run.is_some() && note.kind != NoteKind::Once {
            return Err(WorkflowError::BuilderInvalid(
                "a note for one run is a one-time note".to_string(),
            ));
        }
        let named = match &note.audience {
            NoteAudience::All => None,
            NoteAudience::Only(agents) if agents.is_empty() => {
                return Err(WorkflowError::BuilderInvalid(
                    "a note's audience names no agent".to_string(),
                ));
            }
            NoteAudience::Only(agents) | NoteAudience::Except(agents) => Some(agents),
        };
        if let Some(unknown) = named
            .into_iter()
            .flatten()
            .find(|agent| !ctx.agent_configs.contains_key(*agent))
        {
            return Err(WorkflowError::AgentNotFound(unknown.clone()));
        }
        let recipients = ctx
            .messages
            .roster()
            .into_iter()
            .filter(|agent| self.receives_as_posted(ctx, &note, agent))
            .collect::<Vec<_>>();
        if recipients.is_empty() {
            return Err(WorkflowError::BuilderInvalid(
                "no agent receives this note. Completion verifiers and agents set with notes_by_name_only get a note only when it names them".to_string(),
            ));
        }
        // Checked for every recipient here, fitted to each run when given.
        if !note.images.is_empty() {
            for agent in &recipients {
                check_note_images(ctx, agent, &note)?;
            }
        }
        Ok((note, recipients))
    }

    /// Logs a posted note (once, since notes restored from a checkpoint aren't
    /// posted again), in the log and the event log, and warns about the
    /// agents it can reach through messages although it excludes them.
    fn announce(&self, ctx: &SharedContext, posted: &PostedNote, recipients: &[String]) {
        let first_line = posted.note.text.lines().next().unwrap_or_default();
        log::info!(
            "Workflow '{}': note {} posted from {}, for {}: {}",
            ctx.workflow_name,
            posted.seq,
            source_label(&posted.note.source),
            recipients.join(", "),
            cut(first_line, 160)
        );
        if let Some(events) = &self.events {
            events.append_note(posted);
        }
        for (agent, senders) in self.leaks(ctx, recipients) {
            if !self.warned.lock().insert(agent.clone()) {
                continue;
            }
            let message = format!(
                "Workflow '{}': agent '{agent}' gets a note only when it names it, but {} may message it (MessagingPolicy), so the content of note {} can reach it in a message. If it must stay independent, restrict whom it can hear from.",
                ctx.workflow_name,
                senders
                    .iter()
                    .map(|sender| format!("'{sender}'"))
                    .collect::<Vec<_>>()
                    .join(", "),
                posted.seq
            );
            if self.leak_warns(ctx, &agent) {
                log::warn!("{message}");
            } else {
                log::debug!("{message}");
            }
        }
    }

    /// Checks whether a possible leak of a note to `agent` in a message (see
    /// [`leaks`](Self::leaks)) warrants a warning instead of a debug entry.
    /// Always warn for agents marked independent with `notes_by_name_only`.
    /// Otherwise warn for a completion verifier only if the workflow keeps
    /// messages for finished agents. A verifier runs inside its target's call
    /// during review and otherwise rejects messages unless that setting is
    /// on.
    fn leak_warns(&self, ctx: &SharedContext, agent: &str) -> bool {
        self.by_name_only.contains(agent) || ctx.keeps_messages_for_finished()
    }

    /// The agents that receive a note only when it names them and don't
    /// receive this one, each with the note's `recipients` that the
    /// messaging policy lets message it.
    fn leaks(&self, ctx: &SharedContext, recipients: &[String]) -> Vec<(String, Vec<String>)> {
        ctx.messages
            .roster()
            .into_iter()
            .filter(|agent| {
                self.named_only(
                    agent,
                    crate::workflow::engine::is_verifier_agent(ctx, agent),
                ) && !recipients.contains(agent)
            })
            .filter_map(|agent| {
                let senders = recipients
                    .iter()
                    .filter(|sender| ctx.message_recipients(sender).contains(&agent))
                    .cloned()
                    .collect::<Vec<_>>();
                (!senders.is_empty()).then_some((agent, senders))
            })
            .collect()
    }

    /// Posts the notes written to the control folder since it was last
    /// read. Another caller reading it already, or a writer holding its
    /// lock, leaves them for the next call.
    fn poll(&self, ctx: &SharedContext) {
        let Some(folder) = &self.control else {
            return;
        };
        let Some(_reading) = self.reading.try_lock() else {
            return;
        };
        let offset = self.state.lock().control_offset;
        let batch = match control::read_from(folder, offset) {
            Ok(Some(batch)) => batch,
            Ok(None) => return,
            Err(error) => {
                let error = error.to_string();
                let mut last = self.read_error.lock();
                if last.as_deref() != Some(error.as_str()) {
                    log::warn!(
                        "Workflow '{}': can't read the notes in {}: {error}. They are read again at the next turn.",
                        ctx.workflow_name,
                        folder.display()
                    );
                    *last = Some(error);
                }
                return;
            }
        };
        *self.read_error.lock() = None;
        let mut accepted = Vec::new();
        for entry in batch.entries {
            let checked = entry
                .map_err(|error| format!("it isn't a note ({error})"))
                .and_then(|entry| {
                    let (mut note, recipients) = self
                        .check(ctx, entry.note)
                        .map_err(|error| error.to_string())?;
                    let images = self
                        .keep_images(&mut note)
                        .map_err(|error| format!("its images could not be kept ({error})"))?;
                    Ok((entry.id, entry.at, note, images, recipients))
                });
            match checked {
                Ok(checked) => accepted.push(checked),
                Err(reason) => log::warn!(
                    "Workflow '{}': skipped an entry of {}: {reason}",
                    ctx.workflow_name,
                    folder.join(control::NOTES_FILE).display()
                ),
            }
        }
        // The notes and how much of the file they came from change together,
        // so a checkpoint never holds one without the other.
        let posted = {
            let mut state = self.state.lock();
            let mut posted = Vec::new();
            for (id, at, note, images, recipients) in accepted {
                if id.is_some_and(|id| state.notes.iter().any(|posted| posted.id == id)) {
                    continue;
                }
                posted.push((insert(&mut state, note, images, id, at), recipients));
            }
            state.control_offset = batch.end;
            posted
        };
        let any = !posted.is_empty();
        for (posted, recipients) in posted {
            self.announce(ctx, &posted, &recipients);
        }
        if any {
            self.posted
                .send_modify(|count| *count = count.wrapping_add(1));
        }
    }
}

/// Adds `note`, with its kept `images`, as the next note.
fn insert(
    state: &mut NotesSnapshot,
    note: Note,
    images: Vec<NoteImage>,
    id: Option<Uuid>,
    at: Option<DateTime<Utc>>,
) -> PostedNote {
    let posted = PostedNote {
        id: id.unwrap_or_else(Uuid::new_v4),
        seq: state.notes.last().map_or(0, |note| note.seq) + 1,
        posted_at: at.unwrap_or_else(Utc::now),
        note,
        images,
    };
    state.notes.push(posted.clone());
    posted
}

/// Whether `task` holds note `posted`, in its conversation or pending, as
/// its records say by the note's id. For context it saved without ids, its
/// text says. That is a user message, or context it took and hasn't added, with the
/// note's item whole.
fn holds(task: &arko_agents::Task, posted: &PostedNote) -> bool {
    match task.holding(&note_id(posted.seq)) {
        arko_agents::Holding::Recorded | arko_agents::Holding::Pending => true,
        arko_agents::Holding::Unknown => {
            let text = item_head(posted);
            let unknown = task.unidentified_context();
            unknown
                .pending
                .iter()
                .any(|content| content.contains(&text))
                || in_messages(&unknown.messages, &text)
        }
        _ => false,
    }
}

/// Whether `task`'s conversation holds `posted` whole, by its records, or
/// by its text where only text can say. A note still pending doesn't count.
fn recorded(task: &arko_agents::Task, posted: &PostedNote) -> bool {
    match task.holding(&note_id(posted.seq)) {
        arko_agents::Holding::Recorded => true,
        arko_agents::Holding::Unknown => {
            in_messages(&task.unidentified_context().messages, &item_head(posted))
        }
        _ => false,
    }
}

/// Whether a user message of `messages` has `text`.
fn in_messages(messages: &[&arko_ai::Message], text: &str) -> bool {
    messages.iter().any(|message| {
        message.role == arko_ai::Role::User
            && message
                .content
                .iter()
                .filter_map(arko_ai::Content::as_text)
                .any(|part| part.contains(text))
    })
}

/// The id a task's records and pending context know note `seq` by.
fn note_id(seq: u64) -> String {
    format!("note:{seq}")
}

/// The ids of the notes [`section`] shows of `notes`.
fn shown_ids(notes: &[&PostedNote]) -> Vec<String> {
    notes[..fitting(notes)]
        .iter()
        .map(|posted| note_id(posted.seq))
        .collect()
}

/// Whether `note` may reach run `task_id`. A note for one run reaches
/// that run only.
/// Whether `agent` can be sent the images of `note`. A note for one run
/// goes by the model that run works with, which may not be its agent's.
/// Another goes to every run of the agent, each sent what its model takes,
/// so it is refused only when neither the agent's registered model nor that
/// of a run of its own takes them.
fn check_note_images(ctx: &SharedContext, agent: &str, note: &Note) -> Result<(), WorkflowError> {
    let check = |model: arko_ai::Model| {
        let mut config = ctx.agent_configs.get(agent)?.clone();
        config.llm_config.model = model;
        Some(crate::workflow::engine::check_sendable_images(
            agent,
            &config,
            &note.images,
        ))
    };
    if let Some(run) = note.run {
        let Some(model) = ctx.run_llm_config(agent, run).map(|config| config.model) else {
            return Ok(());
        };
        return check(model).unwrap_or(Ok(()));
    }
    let Some(registered) = ctx.agent_configs.get(agent) else {
        return Ok(());
    };
    let refusal = match check(registered.llm_config.model.clone()) {
        Some(Err(refusal)) => refusal,
        _ => return Ok(()),
    };
    if ctx
        .run_models_of(agent)
        .into_iter()
        .any(|model| matches!(check(model), Some(Ok(()))))
    {
        return Ok(());
    }
    Err(refusal)
}

fn for_run(note: &Note, task_id: Uuid) -> bool {
    note.run.is_none_or(|run| run == task_id)
}

/// Whether `posted` is a one-time note the host skipped for run `task_id`
/// ([`NoteBoard::skip_one_time`]). A note for that run alone isn't.
fn skipped(state: &NotesSnapshot, task_id: Uuid, posted: &PostedNote) -> bool {
    posted.note.kind == NoteKind::Once
        && posted.note.run.is_none()
        && state
            .skipped
            .get(&task_id)
            .is_some_and(|newest| posted.seq <= *newest)
}

/// Whether `c` is a line break or a control character, which a source
/// agent's name may not contain.
fn is_break_or_control(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')
}

/// Trims `text` and checks whether it's a valid note. Normalizes CRLF, lone
/// CR, NEL, U+2028, and U+2029 to LF so every line is indented when
/// displayed. Returns the normalized text or the reason for rejecting it.
pub(crate) fn checked_text(text: &str) -> Result<String, String> {
    let text = text
        .replace("\r\n", "\n")
        .replace(['\r', '\u{85}', '\u{2028}', '\u{2029}'], "\n");
    let text = text.trim();
    if text.is_empty() {
        return Err("a note's text is empty".to_string());
    }
    if text.len() > MAX_NOTE_BYTES {
        return Err(format!(
            "a note may be at most {MAX_NOTE_BYTES} bytes. This one is {} bytes (a document belongs in a file or a memory tier)",
            text.len()
        ));
    }
    Ok(text.to_string())
}

/// How a note's source is named to the agents.
fn source_label(source: &NoteSource) -> String {
    match source {
        NoteSource::Operator => "the operator (the person running this workflow)".to_string(),
        NoteSource::Host => "the workflow (the program running the agents)".to_string(),
        NoteSource::Agent(name) => format!("agent `{name}`"),
    }
}

/// `text` cut to at most `max` bytes, at a character boundary.
fn cut(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// What a note's list item says about its images. It has `count`, and
/// `lost` of them can't be given.
fn images_line(count: usize, lost: usize) -> Option<String> {
    let lost = lost.min(count);
    let given = count - lost;
    Some(match (count, given) {
        (0, _) => return None,
        (1, 1) => "(With an image, shown after this update.)".to_string(),
        (1, _) => "(Its image can't be shown.)".to_string(),
        (_, _) if lost == 0 => format!("(With {count} images, shown after this update.)"),
        (_, 0) => format!("(None of its {count} images can be shown.)"),
        _ => format!(
            "(With {given} of its {count} images, shown after this update. {lost} can't be shown.)"
        ),
    })
}

/// The start of a note's list item, the part that doesn't depend on its
/// images, so a conversation that holds the item holds this.
fn item_head(posted: &PostedNote) -> String {
    format!(
        "\n- Note {} from {}, {}:\n  {}",
        posted.seq,
        source_label(&posted.note.source),
        posted.posted_at.format("%Y-%m-%d %H:%M UTC"),
        posted.note.text.replace('\n', "\n  ")
    )
}

/// One note as a list item. Every line of its text is indented, so no line
/// of a note can pass for a heading of the prompt. Name any missing media.
fn item_with(posted: &PostedNote, lost: LostMedia) -> String {
    let mut text = item_head(posted);
    let count = posted
        .images
        .iter()
        .filter(|image| !matches!(image, NoteImage::Recording(_)))
        .count();
    if let Some(line) = images_line(count, lost.images) {
        if !posted.note.text.is_empty() {
            text.push_str("\n  ");
        }
        text.push_str(&line);
    }
    if lost.recordings > 0 {
        if count > 0 || !posted.note.text.is_empty() {
            text.push_str("\n  ");
        }
        if lost.recordings == 1 {
            text.push_str("(One recording is unavailable.)");
        } else {
            text.push_str(&format!(
                "({} recordings are unavailable.)",
                lost.recordings
            ));
        }
    }
    text
}

/// One note as a list item, with all its images given.
fn item(posted: &PostedNote) -> String {
    item_with(posted, LostMedia::default())
}

/// How many of `notes`, from the first, fit in a prompt or an update, at
/// most [`PROMPT_MAX_NOTES`], and no further note once it would pass
/// [`PROMPT_MAX_BYTES`]. The first always (at least one, when there are
/// any).
fn fitting(notes: &[&PostedNote]) -> usize {
    let mut bytes = 0;
    let mut shown = 0;
    for posted in notes.iter().take(PROMPT_MAX_NOTES) {
        let len = item(posted).len();
        if shown > 0 && bytes + len > PROMPT_MAX_BYTES {
            break;
        }
        bytes += len;
        shown += 1;
    }
    shown
}

fn items(notes: &[&PostedNote], lost: &HashMap<u64, LostMedia>) -> String {
    notes
        .iter()
        .map(|posted| item_with(posted, lost.get(&posted.seq).copied().unwrap_or_default()))
        .collect()
}

/// The notes section of a prompt, with `notes` (newest first) as many as fit,
/// with a line counting the older ones left out. Empty without notes.
fn section(notes: &[&PostedNote]) -> String {
    if notes.is_empty() {
        return String::new();
    }
    let shown = fitting(notes);
    let left = match notes.len() - shown {
        0 => String::new(),
        1 => "\n- (1 earlier note is not shown.)".to_string(),
        left => format!("\n- ({left} earlier notes are not shown.)"),
    };
    format!(
        "{SECTION_MARK}, newest first, each labelled with who wrote it. {NOTES_RULE}\n{}{left}",
        items(&notes[..shown], &HashMap::new())
    )
}

/// New notes for a running agent's context update, oldest first, and how
/// many more come at its next turn boundary. `lost` counts, by note number,
/// the images that can't be given. `hint` is the host's line that ends the
/// update, as its own paragraph. `rule` says whether the update states the
/// rule of notes (the update that comes with another one doesn't repeat it).
fn update(
    notes: &[&PostedNote],
    more: usize,
    lost: &HashMap<u64, LostMedia>,
    hint: Option<&str>,
    rule: bool,
) -> String {
    let intro = if notes.len() == 1 {
        "A new note on your task."
    } else {
        "New notes on your task, oldest first."
    };
    let more = match more {
        0 => String::new(),
        1 => "\n- (1 more note follows at your next turn.)".to_string(),
        more => format!("\n- ({more} more notes follow at your next turn.)"),
    };
    let hint = hint.map(|hint| format!("\n\n{hint}")).unwrap_or_default();
    let rule = if rule {
        format!(" {NOTES_RULE}")
    } else {
        String::new()
    };
    format!("{intro}{rule}{}{more}{hint}", items(notes, lost))
}

/// Posts notes to a running workflow from any task or thread.
///
/// Obtained from [`Workflow::notes_handle`](crate::Workflow::notes_handle).
/// Clones post to the same run. It holds only a weak reference to the
/// workflow. Once the workflow is dropped, `post` returns an error and
/// `notes` returns none.
#[derive(Clone)]
pub struct NotesHandle {
    context: Weak<SharedContext>,
}

impl NotesHandle {
    pub(crate) fn new(context: &Arc<SharedContext>) -> Self {
        Self {
            context: Arc::downgrade(context),
        }
    }

    /// Posts `note`. See [`Workflow::post_note`](crate::Workflow::post_note).
    pub fn post(&self, note: Note) -> Result<PostedNote, WorkflowError> {
        self.post_as(None, note)
    }

    /// Posts `note` under `id`, once. See
    /// [`Workflow::post_note_once`](crate::Workflow::post_note_once).
    pub fn post_once(&self, id: Uuid, note: Note) -> Result<PostedNote, WorkflowError> {
        self.post_as(Some(id), note)
    }

    fn post_as(&self, id: Option<Uuid>, note: Note) -> Result<PostedNote, WorkflowError> {
        let context = self
            .context
            .upgrade()
            .ok_or_else(|| WorkflowError::BuilderInvalid("the workflow was dropped".to_string()))?;
        let posted = context.notes.post(&context, note, id)?;
        // Saved at once while agents run, as a budget change is.
        if let Some(persistence) = context.notes.events.clone()
            && persistence.has_live_runs()
            && let Ok(runtime) = tokio::runtime::Handle::try_current()
        {
            let context = context.clone();
            runtime.spawn(async move {
                if let Err(error) = persistence.write_live_checkpoint(&context, false).await {
                    log::warn!(
                        "Workflow '{}': could not save the posted note: {error}",
                        context.workflow_name
                    );
                }
            });
        }
        Ok(posted)
    }

    /// Returns the number of the newest note delivered to `agent_run_id` in a
    /// prompt or at a turn boundary. Returns 0 if none were delivered. Notes
    /// arrive oldest first, so the run has also received every earlier note
    /// addressed to it.
    /// [`AgentEvent::ContextInjected`](arko_agents::AgentEvent::ContextInjected)
    /// reports the context update with IDs of the form `note:<number>`.
    pub fn given(&self, agent_run_id: Uuid) -> u64 {
        self.context
            .upgrade()
            .map_or(0, |context| context.notes.given(agent_run_id))
    }

    /// Every note posted, oldest first. See
    /// [`Workflow::notes`](crate::Workflow::notes).
    pub fn notes(&self) -> Vec<PostedNote> {
        self.context
            .upgrade()
            .map(|context| context.notes.notes(&context))
            .unwrap_or_default()
    }

    /// A posted note's image. See
    /// [`Workflow::note_image`](crate::Workflow::note_image).
    pub fn image(&self, image: &NoteImage) -> Result<arko_ai::Image, WorkflowError> {
        let context = self
            .context
            .upgrade()
            .ok_or_else(|| WorkflowError::BuilderInvalid("the workflow was dropped".to_string()))?;
        context
            .notes
            .image(image)
            .map_err(WorkflowError::Persistence)
    }
}

impl std::fmt::Debug for NotesHandle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NotesHandle")
            .field("live", &(self.context.strong_count() > 0))
            .finish()
    }
}

/// The notes a run is given at a turn boundary (see
/// [`NoteBoard::update_with_seqs`]).
pub(crate) struct NotesUpdate {
    /// The update of the notes the host and agents wrote, empty without one.
    pub others: String,
    /// The update of the operator's notes, empty without one.
    pub operator: String,
    /// The numbers of the notes `others` shows.
    pub other_seqs: Vec<u64>,
    /// The numbers of the notes `operator` shows.
    pub operator_seqs: Vec<u64>,
    /// The number of the newest note the run counts as given now.
    pub given: u64,
    pub images: Vec<arko_agents::ContextImage>,
}

/// A turn context source that adds the notes an agent run hasn't been given
/// to `inner`'s context, and holds requests as `inner` does.
pub(crate) struct WithNotes<S> {
    pub inner: S,
    pub context: Arc<SharedContext>,
    pub agent_name: String,
    /// The run is a completion verifier's review. It gets only the notes
    /// that name it.
    pub review: bool,
}

impl<S: arko_agents::TurnContextSource> arko_agents::TurnContextSource for WithNotes<S> {
    fn turn_context(&self, task_id: Uuid) -> Option<String> {
        self.context_update(task_id).map(|update| {
            [update.content, update.user_content]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n")
        })
    }

    /// The inner source's context, the notes the run hasn't been given
    /// (`note:<number>`), and its subagent mail (`mail:<id>`). The operator's
    /// notes are the part the user typed, with their own ids.
    fn context_update(&self, task_id: Uuid) -> Option<arko_agents::TurnContext> {
        let mut parts = Vec::new();
        let mut user_content = String::new();
        let mut ids = Vec::new();
        let mut user_ids = Vec::new();
        let mut images = Vec::new();
        let mut marks = std::collections::BTreeMap::new();
        if let Some(inner) = self.inner.context_update(task_id) {
            parts.push(inner.content);
            user_content = inner.user_content;
            ids.extend(inner.ids);
            user_ids.extend(inner.user_ids);
            images.extend(inner.images);
            marks.extend(inner.marks);
        }
        if let Some(notes) = self.context.notes.update_with_seqs(
            &self.context,
            &self.agent_name,
            task_id,
            self.review,
        ) {
            if !notes.others.is_empty() {
                parts.push(notes.others);
            }
            if !notes.operator.is_empty() {
                if !user_content.is_empty() {
                    user_content.push_str("\n\n");
                }
                user_content.push_str(&notes.operator);
            }
            ids.extend(notes.other_seqs.into_iter().map(note_id));
            user_ids.extend(notes.operator_seqs.into_iter().map(note_id));
            images.extend(notes.images);
            marks.insert(NOTES_MARK.to_string(), notes.given);
        }
        if !self.review
            && let Some((mail, mail_ids)) = self.context.subagents.update(task_id)
        {
            parts.push(mail);
            ids.extend(mail_ids);
        }
        (!parts.is_empty() || !user_content.is_empty()).then(|| arko_agents::TurnContext {
            content: parts.join("\n\n"),
            user_content,
            ids,
            user_ids,
            images,
            marks,
        })
    }

    /// Returns `message:<id>` for an agent message delivery.
    fn identify(&self, content: &str) -> Option<String> {
        let rest = content.strip_prefix("Message ")?;
        let (id, rest) = rest.split_once(' ')?;
        let id = Uuid::parse_str(id).ok()?;
        rest.starts_with("from agent '")
            .then(|| format!("message:{id}"))
    }

    /// The workflow's context notices (`workflow-context`, such as context
    /// freshness notices) don't end a call's wait. They reach the agent at
    /// its next turn boundary.
    fn wakes_calls(&self, content: &str) -> bool {
        !crate::messaging::is_context_notice(content)
            && !content.starts_with(crate::freshness::CHANGED_NOTICE_HEAD)
            && self.inner.wakes_calls(content)
    }

    /// A note the run receives and hasn't been given, mail that wakes it (a
    /// review gets none), or what the inner source holds that wakes calls.
    /// The activity notices (an agent started or finished, a wrap-up) wait
    /// for the boundary, as the context notices do.
    fn has_waking_update(&self, task_id: Uuid) -> bool {
        self.context
            .notes
            .has_update(&self.agent_name, task_id, self.review)
            || (!self.review && self.context.subagents.has_waking_mail(task_id))
            || self.inner.has_waking_update(task_id)
    }

    /// A note the run receives and hasn't been given, or what the inner
    /// source holds as a note.
    fn has_waking_note(&self, task_id: Uuid) -> bool {
        self.context
            .notes
            .has_update(&self.agent_name, task_id, self.review)
            || self.inner.has_waking_note(task_id)
    }

    /// The next note posted, the next change of the mailbox, or the inner
    /// source's next change.
    fn update_changed(
        &self,
        task_id: Uuid,
    ) -> Option<std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>> {
        // Subscribed now, before the caller's check.
        let mut notes = self.context.notes.watch();
        let mut mail = self.context.subagents.changes();
        let inner = self.inner.update_changed(task_id);
        Some(Box::pin(async move {
            let inner = async move {
                match inner {
                    Some(inner) => inner.await,
                    None => std::future::pending().await,
                }
            };
            // A channel that closed can't change again.
            let notes = async move {
                if notes.changed().await.is_err() {
                    std::future::pending::<()>().await;
                }
            };
            let mail = async move {
                if mail.changed().await.is_err() {
                    std::future::pending::<()>().await;
                }
            };
            tokio::select! {
                () = notes => {}
                () = mail => {}
                () = inner => {}
            }
        }))
    }

    fn hold_request(&self, task_id: Uuid) -> Option<String> {
        self.inner.hold_request(task_id)
    }
}

#[cfg(test)]
mod tests;
