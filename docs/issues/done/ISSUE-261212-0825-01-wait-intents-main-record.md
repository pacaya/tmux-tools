---
id: ISSUE-261212-0825-01
kind: issue
category: enhancement
status: done
claimed_by: implement-issue@agentmac
claimed_at: 2026-12-14T07:31:49Z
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

## Context Pack — canonical at claim (2026-12-14T07:31:49Z)

**Contract approval:** `dispatch-20261214T024255Z` · canonical · revision check complete

**Issue binding:** `tmux-tools:ISSUE-261212-0825-01` · revision `4f6a49f2269603e03c331372b5d0785a60956829` · sha256 `4a0269594b752cf9932d3922aa40b2b737bd9da6031aef585f5376a309bcb6c5`

**Required source objects:**
- `tmux-tools:PRD-261107-0825-01#p6-host-state` · revision `1f41eda8db269f5fc12a77ef08b0ed951df348ea` · sha256 `a6e99183d80d1737618b27c663456f57246d7511b786d4ae70157a904753b9c4` · `objects/a6e99183d80d1737618b27c663456f57246d7511b786d4ae70157a904753b9c4.md`
- `tmux-tools:PRD-261112-2108-01#p6-state` · revision `1f41eda8db269f5fc12a77ef08b0ed951df348ea` · sha256 `4d5b12b07f1a9c096134dbde3227de3dcf28d356d8c10c39c6b1b8611f565447` · `objects/4d5b12b07f1a9c096134dbde3227de3dcf28d356d8c10c39c6b1b8611f565447.md`
- `tmux-tools:PRD-261212-0226-01#contracts` · revision `1f41eda8db269f5fc12a77ef08b0ed951df348ea` · sha256 `70a4f41841d4e42d5dac0a2857b1e8a7ca51d3b1ea5c18c54778e8645d3c4ef3` · `objects/70a4f41841d4e42d5dac0a2857b1e8a7ca51d3b1ea5c18c54778e8645d3c4ef3.md`
- `tmux-tools:PRD-261212-0226-01#p1-definitions` · revision `1f41eda8db269f5fc12a77ef08b0ed951df348ea` · sha256 `be75b42e0d4536ddd90718a2e837ad23940eda634f8118c8f0eb03b33426c6c1` · `objects/be75b42e0d4536ddd90718a2e837ad23940eda634f8118c8f0eb03b33426c6c1.md`
- `tmux-tools:PRD-261212-0226-01#p2-done` · revision `1f41eda8db269f5fc12a77ef08b0ed951df348ea` · sha256 `c848e9df9e2ee9532bbfa7f54d026f681de1904cbc0db8fb52490f57fdd3e89f` · `objects/c848e9df9e2ee9532bbfa7f54d026f681de1904cbc0db8fb52490f57fdd3e89f.md`

**Bundle manifest:** `.planning-contracts/bundles/ISSUE-261212-0825-01/manifest.json`

**Test seam:** `status --format json`, `wait-idle --format json`, `prompt --format json`, CLI exit code/stderr, and the fake `rex` call log

## Code Review

Outcome: ACCEPTED — no findings

## Resolution

- **Commit:** `feat: Host-neutral wait intents (--for turn|text, --fallback-until), Rex Host state from the Main record, and status-only Rex polls (ISSUE-261212-0825-01)`
- **Route:** `ROUTE: claude — deepseek-suspended` (code-primary feature; Opus `worker-medium` direct implementer).
- **TDD:** red-green at `status --format json` / `wait-idle --format json` / `prompt --format json` / CLI exit code and stderr / fake `rex` call log.
- **Review:** Claude and Codex reviews of the issue diff — Outcome: ACCEPTED — no findings. No scope proposals.
- **Correction:** 1 targeted batch (of 3) for a diff-caused full-suite failure (SUITE-1, `rex_contract::turn_keeps_waiting_after_host_state_turns_null_and_a_failed_read_errors`): test-fixture race (sleep used as synchronization); fixed in `tests/contract/rex.rs` only; both reviewers VERIFIED_FIXED.
- **Suite:** `cargo test --workspace --features test-fixtures --no-fail-fast` — PASS, 605 passed, 0 failed.
- **Live Rex check (closure gate):** pass — `TMUX_TOOLS_LIVE_REX=1 cargo test --features test-fixtures --test integration -- --exact rex_contract::rex_live_contract_suite` (debug build of this tree, Rex 1.0.2-preview.2, api_revision 37): with a Claude pane running a background subagent, `wait-idle --for turn` ended 2.0 s after the last `working` Subagent record, `completion_source: host_state`. Release: ISSUE-261212-0825-05.
- **Environment context:** /tmp/claude-cli-env-rex-follow-ups.md sha256=ef2b744601ecc407242f2d01ba89d3293a0c20ea53021fee0b87a46b6d6cb107 (no ENVIRONMENT_CONFLICT reported).
- **Date:** 2026-12-14 (UTC)
