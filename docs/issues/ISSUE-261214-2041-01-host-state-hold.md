---
id: ISSUE-261214-2041-01
kind: issue
category: bug
status: ready-for-agent
brief_contract: agent-brief.v3
context: tmux-tools
summary: a terminal Host state ends wait-idle and the prompt settle only after the Host state hold, so a short Main done at a subagent's background-job end no longer ends a wait early
terms: [Host state, Host state hold, Main record, Subagent record]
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
      record: PRD-261212-0226-01
      clause: verification
    - relation: requires
      repository: tmux-tools
      record: PRD-261107-0825-01
      clause: p6-host-state
    - relation: requires
      repository: tmux-tools
      record: PRD-261112-2108-01
      clause: p6-state
    - relation: requires
      repository: tmux-tools
      record: PRD-261112-2108-01
      clause: p8-tests
    - relation: implementation_after
      repository: tmux-tools
      record: ISSUE-261212-0825-01
---
## Agent Brief

**Outcome and scope:** Every Host state end of `wait-idle` and of the `prompt` settle, with `--for turn` and without `--for`, passes the Host state hold on every host that reports Host state. A wait no longer ends on one short terminal read.

**Required sources:** PRD-261212-0226-01 P1 (Host state hold), P2.3, Contracts (Wait options), Verification and release items 2 and 4 (Host state hold cases); PRD-261107-0825-01 P6.2; PRD-261112-2108-01 P6.8, P8.4, P8.6.

**Current observable:** On Rex, at the end of a background subagent's own background shell job, a `wait-idle --for turn` poll can read one Main `done` with no Subagent record. The wait then ends with `completion_source: host_state`, `host_state: done` while the subagent still works, observable at `wait-idle --format json`. `prompt` and waits without `--for` end the same way.

**Required change:**
- The shared wait loop applies the Host state hold of PRD-261212-0226-01 P1 before any Host state end: the hold starts at the wait's first read of a terminal state and passes after `--ready-stable-seconds` of reads that each give a terminal state with the same start time (`began_ms`; on Rex the Main record's `updated_at`). The start time identifies the state; the hold's time is not counted from it. P2.7 polls stay status-only during the hold.
- `CONTEXT.md` gains the Host state hold term and the Host state entry names it.

**Acceptance:**
- [ ] Given a fake-`rex` read sequence that replays a subagent's background-job end (Main `working` with a Subagent record `working`; one read of only Main `done`; Main and Subagent `working`; then Main `done` that holds), when `wait-idle --for turn --format json` runs, then it ends only on the held final `done`, with `completion_source: host_state` and `host_state: done`, observable at `wait-idle --format json`.
- [ ] Given the same sequence, when `wait-idle --format json` runs without `--for`, then it ends only on the held final `done`, observable at `wait-idle --format json`.
- [ ] Given the same sequence after a send, when `prompt --format json` runs, then the settle ends only on the held final `done`, observable at `prompt --format json`.
- [ ] Given a Main `done` that holds and whose `updated_at` is more than 1 s before the wait starts, when `wait-idle --for turn` runs with `--ready-stable-seconds 1`, then it does not end before 1 s of hold and ends after it, observable at `wait-idle --format json` `duration_ms`.
- [ ] Given a Main record that stays `done` but whose `updated_at` changes during the hold, when `wait-idle --for turn` runs, then the hold starts again from the change, observable at `wait-idle --format json` `duration_ms`.
- [ ] Given a held Main `blocked`, when `wait-idle --for turn` runs, then it ends with `host_state: blocked`, observable at `wait-idle --format json`.
- [ ] Given a `--timeout` that expires during the hold, when `wait-idle --for turn` runs, then it reports a timeout, observable at `wait-idle --format json` `completion_source: timeout`.
- [ ] Given `--ready-stable-seconds 0`, when `wait-idle --for turn` reads one terminal state, then it ends on that read, observable at `wait-idle --format json`.
- [ ] Given a fake Herdr pane whose `hc get` status reads `done` once and then `working`, when `wait-idle` runs, then that `done` does not end the wait, observable at `wait-idle --format json`.
- [ ] Given a Rex wait in the hold, when the fake `rex` call log is read, then the hold polls made only `program_status` calls and no capture or `size` call, observable at the fake `rex` call log.
- [ ] Given `TMUX_TOOLS_LIVE_REX=1`, in each of 10 runs, a new turn of a Claude pane makes a background subagent wait on its own background shell job; when `wait-idle --for turn` runs, then it ends only after the subagent ends: no `program_status` read during the stable time after the wait shows a Subagent record `working`, in 10 of 10 runs, observable at the live suite result.

**Verification and release:** Default suite passes. The implementer runs `TMUX_TOOLS_LIVE_REX=1` per PRD-261112-2108-01 P8.4 and P8.6 before closing and records the 10-run result in the closing report. The PRD-261212-0226-01 release (ISSUE-261212-0825-05) ships this change; this issue does not release.

**Out of scope:** README and version bump (ISSUE-261212-0825-05); Status report wait rules (PRD-261212-0226-01 P5.3); reading Rex events; changes to the skills in repository `claude`.
