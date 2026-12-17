use agent_experience::*;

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
