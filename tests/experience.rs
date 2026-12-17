use agent_experience::*;
use std::collections::{BTreeMap, BTreeSet};

fn session(source: &str) -> Session {
    serde_json::from_str(source).unwrap()
}

fn first() -> Session {
    session(include_str!("../fixtures/session-1.json"))
}
fn second() -> Session {
    session(include_str!("../fixtures/session-2.json"))
}
fn third() -> Session {
    session(include_str!("../fixtures/session-3.json"))
}

#[test]
fn note_needs_distinct_sessions_and_replay_of_same_id_is_ignored() {
    let mut state = State::new(Config::default()).unwrap();
    assert!(state.ingest(&first()).unwrap());
    assert!(!state.ingest(&first()).unwrap());
    assert!(state.active_notes().is_empty());
    assert!(state.ingest(&second()).unwrap());
    assert!(state.active_notes().is_empty());
    assert!(state.ingest(&third()).unwrap());
    assert_eq!(
        state.active_notes()["test-command"],
        "Run cargo test --locked."
    );
}

#[test]
fn failed_session_cannot_confirm_a_note_but_can_contradict_it() {
    let mut state = State::new(Config::default()).unwrap();
    let mut failed = first();
    failed.success = false;
    state.ingest(&failed).unwrap();
    assert!(state.active_notes().is_empty());
    state.ingest(&second()).unwrap();
    state.ingest(&third()).unwrap();
    assert!(state.active_notes().is_empty());
    let mut fourth = first();
    fourth.id = "fourth".into();
    state.ingest(&fourth).unwrap();
    assert!(state.active_notes().contains_key("test-command"));
    let mut contradiction = first();
    contradiction.id = "contradiction".into();
    contradiction.success = false;
    contradiction.observations[0].confirmed = false;
    contradiction.observations[0].text = "Cargo is not available here.".into();
    state.ingest(&contradiction).unwrap();
    assert!(state.active_notes().is_empty());
}

#[test]
fn competing_confirmed_wording_does_not_activate_a_note() {
    let mut state = State::new(Config::default()).unwrap();
    for item in [first(), second(), third()] {
        state.ingest(&item).unwrap();
    }
    let mut other = first();
    other.id = "other".into();
    other.observations[0].text = "Use cargo nextest.".into();
    state.ingest(&other).unwrap();
    assert!(state.active_notes().is_empty());
}

#[test]
fn tool_pruning_is_reversible_and_never_hides_core_or_new_tools() {
    let mut state = State::new(Config::default()).unwrap();
    for item in [first(), second(), third()] {
        state.ingest(&item).unwrap();
    }
    let catalog = ["run_command", "edit_file", "rare_tool", "new_tool"].map(str::to_owned);
    assert_eq!(state.tools(&catalog).hidden, ["rare_tool"]);
    assert!(
        state
            .tools(&catalog)
            .visible
            .contains(&"new_tool".to_owned())
    );
    assert!(
        state
            .tools(&catalog)
            .visible
            .contains(&"run_command".to_owned())
    );
    state.restore("rare_tool").unwrap();
    assert!(state.tools(&catalog).hidden.is_empty());
}

#[test]
fn a_tool_used_once_is_not_pruned() {
    let mut state = State::new(Config::default()).unwrap();
    let mut item = first();
    item.calls.push("rare_tool".into());
    state.ingest(&item).unwrap();
    state.ingest(&second()).unwrap();
    state.ingest(&third()).unwrap();
    assert!(state.tools(&["rare_tool".into()]).hidden.is_empty());
}

#[test]
fn repeated_failure_suggests_an_alternative_then_escalates() {
    let mut session = session(include_str!("../fixtures/loop.json"));
    assert_eq!(
        loops(&session, &Config::default(), None).unwrap()[0].action,
        LoopAction::SuggestAlternative
    );
    for _ in 0..3 {
        session.failures.push(session.failures[0].clone());
    }
    let advice = loops(&session, &Config::default(), None).unwrap();
    assert_eq!(advice[1].action, LoopAction::Escalate);
}

#[test]
fn a_progress_signal_breaks_the_loop() {
    let mut session = session(include_str!("../fixtures/loop.json"));
    session.failures[1].progress = true;
    assert!(
        loops(&session, &Config::default(), None)
            .unwrap()
            .is_empty()
    );
}

struct Judge;

impl LoopJudge for Judge {
    fn assess(&mut self, _: &str, _: &[Failure]) -> JudgeVerdict {
        JudgeVerdict::Progress
    }
}

#[test]
fn optional_judge_can_suppress_a_false_stuck_signal() {
    let session = session(include_str!("../fixtures/loop.json"));
    assert!(
        loops(&session, &Config::default(), Some(&mut Judge))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn invalid_sessions_are_rejected() {
    let mut state = State::new(Config::default()).unwrap();
    let mut session = first();
    session.calls.push("unknown".into());
    assert!(state.ingest(&session).is_err());
    assert!(
        State::new(Config {
            note_sessions: 1,
            ..Config::default()
        })
        .is_err()
    );
}

#[test]
fn transcript_tool_patterns_activate_only_after_distinct_successes() {
    let mut state = State::new(Config::default()).unwrap();
    for id in ["one", "two", "three"] {
        let mut session = first();
        session.id = id.into();
        state
            .ingest_with_intents(&session, &["test".into()])
            .unwrap();
    }
    assert_eq!(
        state.active_notes()["pattern:tool:test:run_command"],
        "Tool run_command was used for intent test."
    );
}

#[test]
fn jsonl_transcripts_require_explicit_events_and_reject_untyped_payloads() {
    let transcript = r#"{"type":"session_start","id":"raw-1","available_tools":["run_command","rare_tool"],"intents":["test"]}
{"type":"tool_call","name":"run_command"}
{"type":"observation","key":"test-command","text":"Run cargo test --locked.","confirmed":true}
{"type":"failure","fingerprint":"missing-dependency","progress":false}
{"type":"session_end","success":true}
"#;
    let mut state = State::new(Config::default()).unwrap();
    assert!(state.ingest_jsonl(transcript).unwrap());
    assert!(state.intent_tools["test"].contains_key("run_command"));

    let unsafe_input = r#"{"type":"session_start","id":"raw-2","available_tools":[]}
{"type":"message","role":"user","content":"secret raw prompt"}
{"type":"session_end","success":true}
"#;
    let original = state.clone();
    assert!(state.ingest_jsonl(unsafe_input).is_err());
    assert_eq!(state, original);
}

#[test]
fn transcript_ingestion_is_atomic_and_rejects_unknown_fields() {
    let mut state = State::new(Config::default()).unwrap();
    let malformed = r#"{"type":"session_start","id":"atomic","available_tools":[],"raw":"must not persist"}
{"type":"session_end","success":true}
"#;
    assert!(state.ingest_jsonl(malformed).is_err());
    assert!(state.sessions.is_empty());
    assert!(state.ingest_jsonl("{}").is_err());
}

#[test]
fn transcript_rejects_calls_that_are_not_in_the_catalog() {
    let transcript = r#"{"type":"session_start","id":"bad-call","available_tools":["run_command"]}
{"type":"tool_call","name":"edit_file"}
{"type":"session_end","success":true}
"#;
    let error = parse_transcript(transcript).unwrap_err();
    assert!(error.contains("available catalog"));
}

#[test]
fn defragmentation_merges_duplicate_notes_and_retires_bad_evidence() {
    let mut state = State::new(Config::default()).unwrap();
    for item in [first(), second(), third()] {
        state.ingest(&item).unwrap();
    }
    state.notes.get_mut("test-command").unwrap().insert(
        "Run  cargo test --locked!".into(),
        Note {
            text: "Run  cargo test --locked!".into(),
            supporting: ["task-1", "task-2", "task-3"].map(str::to_owned).into(),
            contradicting: BTreeSet::new(),
        },
    );
    state.notes.insert(
        "stale".into(),
        BTreeMap::from([(
            "Old guidance.".into(),
            Note {
                text: "Old guidance.".into(),
                supporting: ["task-1"].map(str::to_owned).into(),
                contradicting: BTreeSet::new(),
            },
        )]),
    );
    state.notes.insert(
        "wrong".into(),
        BTreeMap::from([(
            "Wrong guidance.".into(),
            Note {
                text: "Wrong guidance.".into(),
                supporting: ["task-3"].map(str::to_owned).into(),
                contradicting: ["task-3"].map(str::to_owned).into(),
            },
        )]),
    );

    let report = state.defragment(2).unwrap();
    assert_eq!(report.merged, 1);
    assert_eq!(report.contradicted, 1);
    assert_eq!(report.stale, 1);
    assert_eq!(state.notes["test-command"].len(), 1);
    assert_eq!(
        state.notes["test-command"]
            .values()
            .next()
            .unwrap()
            .supporting
            .len(),
        3
    );
}

#[test]
fn intent_prediction_hides_tools_unused_for_that_intent_and_honors_protection() {
    let mut state = State::new(Config::default()).unwrap();
    for index in 0..3 {
        let mut unrelated = first();
        unrelated.id = format!("unrelated-{index}");
        unrelated.calls = vec!["rare_tool".into()];
        state
            .ingest_with_intents(&unrelated, &["debug".into()])
            .unwrap();
    }
    for index in 0..3 {
        let mut current = first();
        current.id = format!("current-{index}");
        current.calls = vec!["run_command".into()];
        state
            .ingest_with_intents(&current, &["test".into()])
            .unwrap();
    }
    let catalog = ["run_command", "edit_file", "rare_tool"].map(str::to_owned);

    let selection = state.predict_tools(
        &catalog,
        &ToolIntent {
            name: Some("test".into()),
            required_tools: Vec::new(),
        },
    );
    assert_eq!(selection.hidden, ["rare_tool"]);

    let restored = state.predict_tools(
        &catalog,
        &ToolIntent {
            name: Some("test".into()),
            required_tools: vec!["rare_tool".into()],
        },
    );
    assert!(restored.hidden.is_empty());

    state.restore("rare_tool").unwrap();
    assert!(
        state
            .predict_tools(
                &catalog,
                &ToolIntent {
                    name: Some("test".into()),
                    required_tools: Vec::new(),
                }
            )
            .hidden
            .is_empty()
    );

    let malformed_intent = state.predict_tools(
        &catalog,
        &ToolIntent {
            name: Some(" ".into()),
            required_tools: Vec::new(),
        },
    );
    assert!(malformed_intent.hidden.is_empty());
    assert_eq!(malformed_intent.visible, catalog);
}

#[test]
fn old_state_files_without_session_order_remain_compatible() {
    let mut state = State::new(Config::default()).unwrap();
    for item in [first(), second(), third()] {
        state.ingest(&item).unwrap();
    }
    state.session_order.clear();
    let json = serde_json::to_string(&state).unwrap();
    let mut loaded: State = serde_json::from_str(&json).unwrap();
    loaded.validate().unwrap();
    assert_eq!(
        loaded.active_notes()["test-command"],
        "Run cargo test --locked."
    );

    let mut fourth = first();
    fourth.id = "fourth".into();
    loaded.ingest(&fourth).unwrap();
    loaded.validate().unwrap();
}
