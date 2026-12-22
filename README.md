# Agent Experience

Part of [Agent Kit](https://github.com/yeturis/agent-kit), a model-agnostic catalog of independent agent plugins and SDKs.

An agent solves a repository task, then starts the next session without knowing whether that repository's test command actually worked. Agent Experience keeps that learning across sessions. It activates a note only after distinct successful sessions confirm it, hides unused tools without removing them, and suggests an alternative when an agent repeats a failure.

This is a Rust SDK and CLI. It takes explicit session records and emits guidance for the host to apply; it does not modify a model or agent harness. The CLI is offline and calls no model.

## Choose it when

- A note should become reusable only after distinct successful sessions confirm it.
- An unused tool should disappear from a host's selection without being deleted; required and pinned tools remain visible.
- Repeated failures need an alternative or escalation suggestion. The plugin does not stop a run or decide that a tool result is true.

Start with `cargo run --locked -- loops fixtures/loop.json` to see the offline failure-loop example. Use [Agent Task State](https://github.com/yeturis/agent-task-state) instead when the information belongs only to the currently selected task.

```text
session records -> confirmed notes -> starting context
                -> tool usage history -> visible / hidden tools + restore
                -> repeated failures -> alternative / escalation
```

## Run it

```sh
cargo run --locked -- ingest experience.json fixtures/session-1.json
cargo run --locked -- ingest experience.json fixtures/session-2.json
cargo run --locked -- ingest experience.json fixtures/session-3.json
cargo run --locked -- ingest-transcript experience.json fixtures/transcript.jsonl
cargo run --locked -- context experience.json
cargo run --locked -- defrag experience.json 30
cargo run --locked -- tools experience.json fixtures/catalog.json
cargo run --locked -- predict-tools experience.json fixtures/catalog.json fixtures/intent.json
cargo run --locked -- restore experience.json rare_tool
cargo run --locked -- loops fixtures/loop.json
cargo test --locked
```

The example activates `Run cargo test --locked.` only on the third distinct successful session. It hides `rare_tool` after three sessions offering it but never using it. It keeps core tools and newly seen tools visible. Restore pins `rare_tool` so later selections do not hide it again. The loop fixture emits an alternative-approach suggestion after three identical failures; a second threshold escalates to the host. It never stops a run itself.

## Integrate it

| Mechanism | Behavior |
|---|---|
| Notes | Each note key and text needs three distinct successful sessions by default. An explicit contradiction retires it; competing confirmed wording suppresses activation. Replaying the same session ID is ignored. |
| Note defragmentation | `State::defragment` and the `defrag` command merge whitespace/case/punctuation variants of the same note, remove contradicted variants, and retire notes whose latest support is older than the supplied session window. It is an explicit offline operation. |
| Tool pruning | The selection reports `visible` and `hidden` tool names. A tool must be offered in three distinct sessions and never used before it is hidden. Core and pinned tools stay visible. `restore` persists a pin. Intent-aware selection can also hide a tool used in unrelated intents when that tool was repeatedly offered but unused for the current intent. Required tools remain visible. |
| Failure loops | The same fingerprint must recur without a progress signal. The default suggests an alternative at three repeats and escalation at six. An optional Rust `LoopJudge` can suppress false positives or escalate sooner; the CLI uses no judge. |

## Raw transcript ingestion

JSONL ingestion accepts only five explicitly shaped event types. The file must start with `session_start` and end with `session_end`:

```jsonl
{"type":"session_start","id":"task-4","available_tools":["run_command","rare_tool"],"intents":["test"]}
{"type":"tool_call","name":"run_command"}
{"type":"observation","key":"test-command","text":"Run cargo test --locked.","confirmed":true}
{"type":"failure","fingerprint":"missing-dependency","progress":false}
{"type":"session_end","success":true}
```

Unknown event types and fields are rejected. In particular, the parser does not accept raw messages, model responses, tool arguments, environment values, or arbitrary payloads. Only curated observations, tool names, failure fingerprints, and intent labels are copied into state. This prevents accidental retention of fields outside the schema; hosts must still remove secrets from values they explicitly choose to store. Parsing and validation complete before state changes.

An intent file for predictive selection has this shape:

```json
{
  "name": "test",
  "required_tools": ["run_command"]
}
```

`name` is optional. Without intent history, predictive selection falls back to the existing global history rule. The result is reversible because hidden tools are reported, not deleted, and `restore` persists a pin.

Configuration thresholds default to three and must be at least two. Hosts can change thresholds and core tool names through `Config`. Successful sessions with explicit intent labels automatically propose factual tool-use notes after the same tool recurs across distinct sessions. This does not infer commands, arguments, or causation. The state is a JSON file; this version does not synchronize concurrent writers or make a semantic judgment. The host must supply observations and failure fingerprints, and must protect state if it contains private repository details. All commands are offline and make no model or network calls.

Inspired by [Microsoft Research's TokenEconomizer](https://www.microsoft.com/en-us/research/blog/tokeneconomizer-learning-from-experience-to-make-ai-coding-agents-more-efficient/): confirm repository-specific knowledge across sessions, prune only with history, and intervene in repeated failures. This is an independent Rust implementation, not a port or a claim of equivalent savings. No cost savings are measured here. Related kits: [Agent Eval Gate](https://github.com/yeturis/agent-eval-gate) and [Verified Workflow Replay](https://github.com/yeturis/verified-workflow-replay).

[MIT license](LICENSE).
