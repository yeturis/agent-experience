# Agent Experience

An agent solves a repository task, then starts the next session without knowing whether that repository's test command actually worked. Agent Experience keeps that learning across sessions. It activates a note only after distinct successful sessions confirm it, hides unused tools without removing them, and suggests an alternative when an agent repeats a failure.

This is a Rust SDK and CLI. It takes explicit session records and emits guidance for the host to apply; it does not modify a model or agent harness. The CLI is offline and calls no model.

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
cargo run --locked -- context experience.json
cargo run --locked -- tools experience.json fixtures/catalog.json
cargo run --locked -- restore experience.json rare_tool
cargo run --locked -- loops fixtures/loop.json
cargo test --locked
```

The example activates `Run cargo test --locked.` only on the third distinct successful session. It hides `rare_tool` after three sessions offering it but never using it. It keeps core tools and newly seen tools visible. Restore pins `rare_tool` so later selections do not hide it again. The loop fixture emits an alternative-approach suggestion after three identical failures; a second threshold escalates to the host. It never stops a run itself.

## Integrate it

| Mechanism | Behavior |
|---|---|
| Notes | Each note key and text needs three distinct successful sessions by default. An explicit contradiction retires it; competing confirmed wording suppresses activation. Replaying the same session ID is ignored. |
| Tool pruning | The selection reports `visible` and `hidden` tool names. A tool must be offered in three distinct sessions and never used before it is hidden. Core tools and pinned tools stay visible. `restore` persists a pin. |
| Failure loops | The same fingerprint must recur without a progress signal. The default suggests an alternative at three repeats and escalation at six. An optional Rust `LoopJudge` can suppress false positives or escalate sooner; the CLI uses no judge. |

Configuration thresholds default to three and must be at least two. Hosts can change thresholds and core tool names through `Config`. The state is a JSON file; this version does not synchronize concurrent writers, ingest raw transcripts, discover patterns automatically, or make a semantic judgment. The host must supply observations and failure fingerprints, and must protect state if it contains private repository details.

Inspired by [Microsoft Research's TokenEconomizer](https://www.microsoft.com/en-us/research/blog/tokeneconomizer-learning-from-experience-to-make-ai-coding-agents-more-efficient/): confirm repository-specific knowledge across sessions, prune only with history, and intervene in repeated failures. This is an independent Rust implementation, not a port or a claim of equivalent savings. No cost savings are measured here. Related kits: [Agent Eval Gate](https://github.com/yeturis/agent-eval-gate) and [Verified Workflow Replay](https://github.com/yeturis/verified-workflow-replay).

[MIT license](LICENSE).
