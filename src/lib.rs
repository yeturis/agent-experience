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
    pub sessions: BTreeSet<String>,
    pub notes: BTreeMap<String, BTreeMap<String, Note>>,
    pub tools: BTreeMap<String, ToolHistory>,
    pub pinned: BTreeSet<String>,
}

impl State {
    pub fn new(config: Config) -> Result<Self, String> {
        validate_config(&config)?;
        Ok(Self {
            config,
            sessions: BTreeSet::new(),
            notes: BTreeMap::new(),
            tools: BTreeMap::new(),
            pinned: BTreeSet::new(),
        })
    }

    pub fn validate(&self) -> Result<(), String> {
        validate_config(&self.config)
    }

    pub fn ingest(&mut self, session: &Session) -> Result<bool, String> {
        validate(session)?;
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
        self.sessions.insert(session.id.clone());
        Ok(true)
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
        let mut visible = BTreeSet::new();
        let mut hidden = BTreeSet::new();
        for tool in catalog {
            let history = self.tools.get(tool);
            let offered =
                history.is_some_and(|history| history.offered.len() >= self.config.tool_sessions);
            let used = history.is_some_and(|history| !history.used.is_empty());
            if offered
                && !used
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
