---
id: ISSUE-261212-0825-01
kind: issue
category: enhancement
status: ready-for-agent
brief_contract: agent-brief.v3
context: tmux-tools
summary: Host-neutral wait intents (--for turn|text, --fallback-until), Rex Host state from the Main record, and status-only Rex polls
terms: [Host state, Main record, Subagent record, Turn observation, Readiness, Idle detection]
contract:
  schema: planning-contracts.record.v1
  clauses:
    - id: acceptance
      heading: Agent Brief
  references:
    - relation: requires
      repository: tmux-tools
      record: PRD-261212-0226-01
      clause: p1-definitions
    - relation: requires
      repository: tmux-tools
      record: PRD-261212-0226-01
      clause: p2-done
    - relation: requires
      repository: tmux-tools
      record: PRD-261212-0226-01
      clause: contracts
    - relation: requires
      repository: tmux-tools
      record: PRD-261112-2108-01
      clause: p6-state
    - relation: requires
      repository: tmux-tools
      record: PRD-261107-0825-01
      clause: p6-host-state
---
## Agent Brief

**Outcome and scope:** `wait-idle` and `prompt` gain the `--for turn|text` and `--fallback-until` wait intents on every host, and Rex Host state, submit confirmation, Turn observation, and settle use the Main record. Owns PRD-261212-0226-01 P2.1–P2.7 and the matching rules in PRD-261112-2108-01 P6.2 and P6.6–P6.8, except their `app=tmux-tools` clauses. Excludes the skill migration (P2.8), Status reports (P5), and the README (P6.2).

**Required sources:** PRD-261212-0226-01 P1 (terms), P2 (wait intents, Rex poll), Contracts (wait options, `completion_source`, Rex Host state); PRD-261112-2108-01 P6 (revised Rex state and submit rules); PRD-261107-0825-01 P6.2 (behavior without `--for`).

**Current observable:** On Rex, a finished Subagent record newer than a `working` Main record makes `status --format json` report `host_state: done`, and a wait without explicit options ends early. Each Rex poll captures the full scrollback.

**Required change:**
- Rex Host state, `host_word`, submit confirmation, Turn observation, and settle per PRD-261112-2108-01 P6.2 and P6.6–P6.8. Subagent-only `working` does not count as Turn observation in the shared wait loop.
- `--for turn|text` and `--fallback-until` per P2.2–P2.5, with explicit-option detection through Clap. `--fallback-until` takes the same syntax as `--until`: the Rust `regex` crate (version 1).
- `completion_source` and the ending Host-state snapshot in `--format json` per P2.6.
- Rex status-only polls per P2.7.

**Acceptance:**
- [ ] Given a Rex pane with a `working` Main record and a newer `done` Subagent record, when `status --format json` runs, then `host_state` is `working`, observable at the CLI.
- [ ] Given a Main record `idle` and a Subagent record `working`, when `wait-idle --for turn` runs, then it does not end until the Subagent record clears, then ends with `completion_source: host_state`, observable at `wait-idle --format json`.
- [ ] Given a pane with Host state `working` whose screen shows the regex, when `wait-idle --for text --until <regex>` runs, then it ends with `completion_source: text`; with `--for turn --fallback-until <regex>` it keeps waiting, observable at `wait-idle --format json`.
- [ ] Given Host state `done` and no matching text, when `wait-idle --for text --until <regex>` runs, then it times out, observable at `wait-idle --format json`.
- [ ] Given a host with Host state `null`, when `wait-idle --for turn --fallback-until <regex>` runs on a screen that later matches, then it ends with `completion_source: fallback_regex`; on a quiet screen with no match it times out, observable at `wait-idle --format json`.
- [ ] Given Host state seen once and then `null`, when `wait-idle --for turn` runs, then it keeps waiting until the timeout; given a failing status read, it exits with an error, observable at the CLI exit code and stderr.
- [ ] Given each P2.5 combination, when `prompt` or `wait-idle` runs, then it exits 1 and `prompt` sends nothing, observable at the CLI and the fake `rex` call log.
- [ ] Given a Main record unchanged since before the send and a Subagent record in `working` written after the send, when `prompt --format json` runs, then it ends at the timeout with `submit: accepted` and `turn_observed: false`, observable at `prompt --format json`.
- [ ] Given a stale terminal Main record from before the send, when `prompt --for turn` settles, then it keeps waiting; a Main record `done` after the send ends it without a `working` record seen first, observable at `prompt --format json`.
- [ ] Given a Rex wait decided by Host state, when it polls, then the fake `rex` sees no `capture` or `size` call before the wait ends and exactly one capture at the end, observable at the fake call log.
- [ ] Given Host state `null` and no `--fallback-until`, when `wait-idle --for turn` runs, then an `unknown` screen keeps waiting and Readiness ends the wait with `completion_source: surface`; with `--idle-seconds`, a quiet `unknown` screen ends with `screen_idle` and a `busy` screen never ends it, observable at `wait-idle --format json`.
- [ ] Given Host state changes after the wait ends, when `wait-idle --format json` prints its result, then `host_state` is the value that ended the wait, observable at `wait-idle --format json`.
- [ ] Given calls without `--for`, when the existing contract suite runs, then results are unchanged except where the revised Rex P6.2 and P6.6–P6.8 rules change them, observable at `cargo test --workspace --features test-fixtures`.

**Verification and release:** `cargo test --workspace --features test-fixtures` passes; The implementer runs `TMUX_TOOLS_LIVE_REX=1` with a Claude pane that runs a background subagent, where `wait-idle --for turn` ends only after the subagent ends; it gates closure and its result goes in the closing report. Released by ISSUE-261212-0825-05.

**Out of scope:** skill edits in repository `claude`; `-s` block addressing; `resume_command`; Status reports; event streams.
