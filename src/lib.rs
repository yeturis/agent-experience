use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub note_sessions: usize,
    pub tool_sessions: usize,
    pub loop_repeats: usize,
    pub core_tools: BTreeSet<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            note_sessions: 3,
            tool_sessions: 3,
            loop_repeats: 3,
            core_tools: ["run_command", "edit_file", "read_file"]
                .map(str::to_owned)
                .into(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub key: String,
    pub text: String,
    pub confirmed: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Failure {
    pub fingerprint: String,
    pub progress: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Session {
    pub id: String,
    pub success: bool,
    pub available_tools: Vec<String>,
    pub calls: Vec<String>,
    #[serde(default)]
    pub observations: Vec<Observation>,
    #[serde(default)]
    pub failures: Vec<Failure>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    pub text: String,
    pub supporting: BTreeSet<String>,
    pub contradicting: BTreeSet<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ToolHistory {
    pub offered: BTreeSet<String>,
    pub used: BTreeSet<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub config: Config,
    #[serde(default)]
    pub session_order: Vec<String>,
    pub sessions: BTreeSet<String>,
    #[serde(default)]
    pub notes: BTreeMap<String, BTreeMap<String, Note>>,
    #[serde(default)]
    pub tools: BTreeMap<String, ToolHistory>,
    #[serde(default)]
    pub intent_tools: BTreeMap<String, BTreeMap<String, ToolHistory>>,
    #[serde(default)]
    pub pinned: BTreeSet<String>,
}

impl State {
    pub fn new(config: Config) -> Result<Self, String> {
        validate_config(&config)?;
        Ok(Self {
            config,
            session_order: Vec::new(),
            sessions: BTreeSet::new(),
            notes: BTreeMap::new(),
            tools: BTreeMap::new(),
            intent_tools: BTreeMap::new(),
            pinned: BTreeSet::new(),
        })
    }

    pub fn validate(&self) -> Result<(), String> {
        validate_config(&self.config)?;
        if self.session_order.is_empty() {
            return Ok(());
        }
        let ordered: BTreeSet<_> = self.session_order.iter().collect();
        let sessions: BTreeSet<_> = self.sessions.iter().collect();
        if ordered.len() != self.session_order.len() || !ordered.is_subset(&sessions) {
            return Err("session order must contain unique ingested sessions".into());
        }
        Ok(())
    }

    pub fn ingest(&mut self, session: &Session) -> Result<bool, String> {
        self.ingest_with_intents(session, &[])
    }

    pub fn ingest_with_intents(
        &mut self,
        session: &Session,
        intents: &[String],
    ) -> Result<bool, String> {
        validate(session)?;
        if intents.iter().any(|intent| intent.trim().is_empty()) {
            return Err("intent names cannot be empty".into());
        }
        if self.sessions.contains(&session.id) {
            return Ok(false);
        }
        for observation in &session.observations {
            let variants = self.notes.entry(observation.key.clone()).or_default();
            if observation.confirmed && !session.success {
                continue;
            }
            if !observation.confirmed {
                for note in variants.values_mut() {
                    note.contradicting.insert(session.id.clone());
                }
            }
            let note = variants
                .entry(observation.text.clone())
                .or_insert_with(|| Note {
                    text: observation.text.clone(),
                    supporting: BTreeSet::new(),
                    contradicting: BTreeSet::new(),
                });
            if observation.confirmed {
                note.supporting.insert(session.id.clone());
            } else {
                note.contradicting.insert(session.id.clone());
            }
        }
        for tool in &session.available_tools {
            self.tools
                .entry(tool.clone())
                .or_default()
                .offered
                .insert(session.id.clone());
        }
        for tool in &session.calls {
            self.tools
                .entry(tool.clone())
                .or_default()
                .used
                .insert(session.id.clone());
        }
        for intent in intents {
            for tool in &session.available_tools {
                self.intent_tools
                    .entry(intent.clone())
                    .or_default()
                    .entry(tool.clone())
                    .or_default()
                    .offered
                    .insert(session.id.clone());
            }
            for tool in &session.calls {
                self.intent_tools
                    .entry(intent.clone())
                    .or_default()
                    .entry(tool.clone())
                    .or_default()
                    .used
                    .insert(session.id.clone());
            }
            if session.success {
                let used: BTreeSet<_> = session.calls.iter().collect();
                for tool in used {
                    let key = format!("pattern:tool:{intent}:{tool}");
                    let text = format!("Tool {tool} was used for intent {intent}.");
                    let note = self
                        .notes
                        .entry(key)
                        .or_default()
                        .entry(text.clone())
                        .or_insert_with(|| Note {
                            text,
                            supporting: BTreeSet::new(),
                            contradicting: BTreeSet::new(),
                        });
                    note.supporting.insert(session.id.clone());
                }
            }
        }
        self.session_order.push(session.id.clone());
        self.sessions.insert(session.id.clone());
        Ok(true)
    }

    /// Ingest a single, explicitly shaped JSONL transcript.
    ///
    /// Only the documented event fields are accepted. Raw messages, command
    /// arguments, and arbitrary payloads are rejected instead of persisted.
    pub fn ingest_jsonl(&mut self, transcript: &str) -> Result<bool, String> {
        let session = parse_transcript(transcript)?;
        self.ingest_with_intents(&session.session, &session.intents)
    }

    pub fn ingest_transcript(&mut self, transcript: &str) -> Result<bool, String> {
        self.ingest_jsonl(transcript)
    }

    pub fn active_notes(&self) -> BTreeMap<String, String> {
        self.notes
            .iter()
            .filter_map(|(key, variants)| {
                let mut eligible = variants.values().filter(|note| {
                    note.contradicting.is_empty()
                        && note.supporting.len() >= self.config.note_sessions
                });
                let first = eligible.next()?;
                if eligible.next().is_some() {
                    return None;
                }
                if variants.values().any(|note| {
                    note.text != first.text
                        && !note.supporting.is_empty()
                        && note.contradicting.is_empty()
                }) {
                    return None;
                }
                Some((key.clone(), first.text.clone()))
            })
            .collect()
    }

    pub fn tools(&self, catalog: &[String]) -> ToolSelection {
        self.predict_tools(
            catalog,
            &ToolIntent {
                name: None,
                required_tools: Vec::new(),
            },
        )
    }

    pub fn predict_tools(&self, catalog: &[String], intent: &ToolIntent) -> ToolSelection {
        if intent
            .name
            .as_deref()
            .is_some_and(|name| name.trim().is_empty())
            || intent
                .required_tools
                .iter()
                .any(|tool| tool.trim().is_empty())
        {
            return ToolSelection {
                visible: catalog.to_vec(),
                hidden: Vec::new(),
            };
        }
        let mut visible = BTreeSet::new();
        let mut hidden = BTreeSet::new();
        for tool in catalog {
            let history = self.tools.get(tool);
            let offered =
                history.is_some_and(|history| history.offered.len() >= self.config.tool_sessions);
            let used = history.is_some_and(|history| !history.used.is_empty());
            let intent_history = intent.name.as_ref().and_then(|name| {
                self.intent_tools
                    .get(name)
                    .and_then(|history| history.get(tool))
            });
            let intent_has_history = intent_history
                .is_some_and(|history| history.offered.len() >= self.config.tool_sessions);
            let unused = if intent_has_history {
                intent_history.is_some_and(|history| history.used.is_empty())
            } else {
                !used
            };
            let required = intent.required_tools.contains(tool);
            if offered
                && unused
                && !required
                && !self.config.core_tools.contains(tool)
                && !self.pinned.contains(tool)
            {
                hidden.insert(tool.clone());
            } else {
                visible.insert(tool.clone());
            }
        }

        ToolSelection {
            visible: visible.into_iter().collect(),
            hidden: hidden.into_iter().collect(),
        }
    }

    pub fn tools_for_intent(&self, catalog: &[String], intent: &ToolIntent) -> ToolSelection {
        self.predict_tools(catalog, intent)
    }

    pub fn defragment(&mut self, stale_after_sessions: usize) -> Result<DefragmentReport, String> {
        if stale_after_sessions < 1 {
            return Err("stale session threshold must be at least one".into());
        }
        let positions = self.session_positions();
        let session_count = self.sessions.len();
        let mut report = DefragmentReport::default();

        self.notes.retain(|_, variants| {
            let mut merged: BTreeMap<String, Note> = BTreeMap::new();
            for note in variants.values() {
                let normalized = normalize_note(&note.text);
                let entry = merged.entry(normalized.clone()).or_insert_with(|| Note {
                    text: note.text.clone(),
                    supporting: BTreeSet::new(),
                    contradicting: BTreeSet::new(),
                });
                if entry.text.len() > note.text.len()
                    || (entry.text.len() == note.text.len() && note.text < entry.text)
                {
                    entry.text = note.text.clone();
                }
                entry.supporting.extend(note.supporting.iter().cloned());
                entry
                    .contradicting
                    .extend(note.contradicting.iter().cloned());
            }
            report.merged += variants.len().saturating_sub(merged.len());
            merged.retain(|_, note| {
                if !note.contradicting.is_empty() {
                    report.contradicted += 1;
                    return false;
                }
                let last_position = note
                    .supporting
                    .iter()
                    .filter_map(|session| positions.get(session))
                    .max()
                    .copied();
                let stale = last_position.is_some_and(|position| {
                    session_count.saturating_sub(position + 1) >= stale_after_sessions
                }) || (note.supporting.is_empty()
                    && session_count >= stale_after_sessions);
                if stale {
                    report.stale += 1;
                }
                !stale
            });
            report.remaining += merged.len();
            *variants = merged
                .into_values()
                .map(|note| (note.text.clone(), note))
                .collect();
            !variants.is_empty()
        });
        Ok(report)
    }

    fn session_positions(&self) -> BTreeMap<String, usize> {
        if self.session_order.is_empty() {
            BTreeMap::new()
        } else {
            let legacy_count = self.sessions.len().saturating_sub(self.session_order.len());
            self.session_order
                .iter()
                .enumerate()
                .map(|(index, session)| (session.clone(), legacy_count + index))
                .collect()
        }
    }

    pub fn restore(&mut self, tool: &str) -> Result<(), String> {
        if tool.trim().is_empty() {
            return Err("tool name cannot be empty".into());
        }
        self.pinned.insert(tool.to_owned());
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ToolSelection {
    pub visible: Vec<String>,
    pub hidden: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ToolIntent {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub required_tools: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct DefragmentReport {
    pub merged: usize,
    pub contradicted: usize,
    pub stale: usize,
    pub remaining: usize,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum TranscriptEvent {
    SessionStart {
        id: String,
        available_tools: Vec<String>,
        #[serde(default)]
        intents: Vec<String>,
    },
    Observation {
        key: String,
        text: String,
        confirmed: bool,
    },
    ToolCall {
        name: String,
    },
    Failure {
        fingerprint: String,
        progress: bool,
    },
    SessionEnd {
        success: bool,
    },
}

#[derive(Clone, Debug)]
pub struct Transcript {
    pub session: Session,
    pub intents: Vec<String>,
}

pub fn parse_transcript(input: &str) -> Result<Transcript, String> {
    let mut started = None;
    let mut ended = false;
    let mut session = Session {
        id: String::new(),
        success: false,
        available_tools: Vec::new(),
        calls: Vec::new(),
        observations: Vec::new(),
        failures: Vec::new(),
    };
    let mut intents = Vec::new();

    for (index, line) in input.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let event: TranscriptEvent = serde_json::from_str(line).map_err(|_| {
            format!(
                "invalid transcript event on line {} (event does not match the documented schema)",
                index + 1
            )
        })?;
        if ended {
            return Err(format!(
                "invalid transcript event on line {}: session already ended",
                index + 1
            ));
        }
        match event {
            TranscriptEvent::SessionStart {
                id,
                available_tools,
                intents: event_intents,
            } => {
                if started.is_some() {
                    return Err("transcript has more than one session_start event".into());
                }
                session.id = id;
                session.available_tools = available_tools;
                intents = event_intents;
                started = Some(());
            }
            TranscriptEvent::Observation {
                key,
                text,
                confirmed,
            } => {
                require_started(started.is_some(), index)?;
                session.observations.push(Observation {
                    key,
                    text,
                    confirmed,
                });
            }
            TranscriptEvent::ToolCall { name } => {
                require_started(started.is_some(), index)?;
                session.calls.push(name);
            }
            TranscriptEvent::Failure {
                fingerprint,
                progress,
            } => {
                require_started(started.is_some(), index)?;
                session.failures.push(Failure {
                    fingerprint,
                    progress,
                });
            }
            TranscriptEvent::SessionEnd { success } => {
                require_started(started.is_some(), index)?;
                session.success = success;
                ended = true;
            }
        }
    }

    if started.is_none() {
        return Err("transcript is missing a session_start event".into());
    }
    if !ended {
        return Err("transcript is missing a session_end event".into());
    }
    validate(&session)?;
    if intents.iter().any(|intent| intent.trim().is_empty()) {
        return Err("intent names cannot be empty".into());
    }
    Ok(Transcript { session, intents })
}

fn require_started(started: bool, line: usize) -> Result<(), String> {
    if started {
        Ok(())
    } else {
        Err(format!(
            "invalid transcript event on line {}: session_start must be first",
            line + 1
        ))
    }
}

fn normalize_note(text: &str) -> String {
    text.split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
        .trim_end_matches(|character: char| character.is_ascii_punctuation())
        .to_owned()
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LoopAction {
    SuggestAlternative,
    Escalate,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct LoopAdvice {
    pub fingerprint: String,
    pub repeats: usize,
    pub action: LoopAction,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum JudgeVerdict {
    Stuck,
    Progress,
    Unknown,
}

pub trait LoopJudge {
    fn assess(&mut self, fingerprint: &str, failures: &[Failure]) -> JudgeVerdict;
}

pub fn loops(
    session: &Session,
    config: &Config,
    mut judge: Option<&mut dyn LoopJudge>,
) -> Result<Vec<LoopAdvice>, String> {
    validate_config(config)?;
    let mut advice = Vec::new();
    let mut last = None;
    let mut streak = Vec::new();
    for failure in &session.failures {
        if last.as_ref() != Some(&failure.fingerprint) || failure.progress {
            streak.clear();
        }
        if failure.progress {
            last = Some(failure.fingerprint.clone());
            continue;
        }
        last = Some(failure.fingerprint.clone());
        streak.push(failure.clone());
        let at_escalation = streak.len().saturating_sub(config.loop_repeats) == config.loop_repeats;
        if streak.len() == config.loop_repeats || at_escalation {
            let verdict = judge.as_mut().map_or(JudgeVerdict::Unknown, |judge| {
                judge.assess(&failure.fingerprint, &streak)
            });
            if verdict == JudgeVerdict::Progress {
                continue;
            }
            advice.push(LoopAdvice {
                fingerprint: failure.fingerprint.clone(),
                repeats: streak.len(),
                action: if verdict == JudgeVerdict::Stuck || at_escalation {
                    LoopAction::Escalate
                } else {
                    LoopAction::SuggestAlternative
                },
            });
        }
    }
    Ok(advice)
}

fn validate_config(config: &Config) -> Result<(), String> {
    if config.note_sessions < 2 || config.tool_sessions < 2 || config.loop_repeats < 2 {
        return Err("note and tool confirmation need at least two sessions; loop detection needs at least two failures".into());
    }
    if config.core_tools.iter().any(|tool| tool.trim().is_empty()) {
        return Err("core tool names cannot be empty".into());
    }
    Ok(())
}

fn validate(session: &Session) -> Result<(), String> {
    if session.id.trim().is_empty() {
        return Err("session ID cannot be empty".into());
    }
    if session
        .available_tools
        .iter()
        .chain(&session.calls)
        .any(|name| name.trim().is_empty())
    {
        return Err("tool names cannot be empty".into());
    }
    if session
        .calls
        .iter()
        .any(|tool| !session.available_tools.contains(tool))
    {
        return Err("called tools must be in the session's available catalog".into());
    }
    if session
        .observations
        .iter()
        .any(|note| note.key.trim().is_empty() || note.text.trim().is_empty())
    {
        return Err("observation key and text cannot be empty".into());
    }
    if session
        .failures
        .iter()
        .any(|failure| failure.fingerprint.trim().is_empty())
    {
        return Err("failure fingerprint cannot be empty".into());
    }
    Ok(())
}
