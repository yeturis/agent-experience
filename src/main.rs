use std::{env, fs, path::Path, process::ExitCode};

use agent_experience::{Config, Session, State, loops};
use serde::{Serialize, de::DeserializeOwned};

fn read<T: DeserializeOwned>(path: &str) -> Result<T, String> {
    let text = fs::read_to_string(path).map_err(|error| format!("cannot read {path}: {error}"))?;
    serde_json::from_str(&text).map_err(|error| format!("invalid JSON in {path}: {error}"))
}

fn save(path: &str, state: &State) -> Result<(), String> {
    let temp = format!("{path}.tmp");
    let data = serde_json::to_vec_pretty(state).map_err(|error| error.to_string())?;
    fs::write(&temp, data).map_err(|error| format!("cannot write {temp}: {error}"))?;
    fs::rename(&temp, path).map_err(|error| format!("cannot replace {path}: {error}"))
}

fn print<T: Serialize>(value: &T) -> Result<(), String> {
    println!(
        "{}",
        serde_json::to_string_pretty(value).map_err(|error| error.to_string())?
    );
    Ok(())
}

fn state(path: &str) -> Result<State, String> {
    if Path::new(path).exists() {
        let state: State = read(path)?;
        state.validate()?;
        Ok(state)
    } else {
        State::new(Config::default())
    }
}

fn run() -> Result<(), String> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.len() == 1 && (args[0] == "--help" || args[0] == "-h") {
        println!("agent-experience ingest <state.json> <session.json>");
        println!("agent-experience context <state.json>");
        println!("agent-experience tools <state.json> <catalog.json>");
        println!("agent-experience restore <state.json> <tool>");
        println!("agent-experience loops <session.json>");
        return Ok(());
    }
    match args.as_slice() {
        [command, file, input] if command == "ingest" => {
            let mut state = state(file)?;
            let session = read(input)?;
            let added = state.ingest(&session)?;
            if added {
                save(file, &state)?;
            }
            print(&serde_json::json!({"added": added, "active_notes": state.active_notes()}))
        }
        [command, file] if command == "context" => print(&state(file)?.active_notes()),
        [command, file, input] if command == "tools" => {
            let catalog: Vec<String> = read(input)?;
            print(&state(file)?.tools(&catalog))
        }
        [command, file, tool] if command == "restore" => {
            let mut state = state(file)?;
            state.restore(tool)?;
            save(file, &state)?;
            print(&serde_json::json!({"pinned": tool}))
        }
        [command, file] if command == "loops" => {
            let session: Session = read(file)?;
            print(&loops(&session, &Config::default(), None)?)
        }
        _ => Err("usage: agent-experience <ingest|context|tools|restore|loops> ...".into()),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(1)
        }
    }
}
