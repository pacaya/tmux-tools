---
id: PRD-261212-0226-01
kind: prd
status: active
scale: epic
stakes: internal
gate: passed 2026-12-12
contracts: approved 2026-12-12
contexts: [tmux-tools]
terms: [Host, Host state, Host capabilities, Rex block, Main record, Subagent record, Resume command, Status report, Keep-alive wrap, Turn observation, Readiness, Idle detection]
contract:
  schema: planning-contracts.record.v1
  clauses:
    - id: problem
      heading: Problem Statement
    - id: outcome
      heading: Outcome and scope
    - id: p1-definitions
      heading: P1 — Definitions
    - id: p2-done
      heading: P2 — Wait intents and done from the main record
    - id: p3-addressing
      heading: P3 — Block addressing and lookup
    - id: p4-resume
      heading: P4 — Resume command
    - id: p5-status-report
      heading: P5 — Status report from launch and execute
    - id: p6-order
      heading: P6 — Delivery order and release
    - id: contracts
      heading: Contracts
    - id: verification
      heading: Verification and release
  references:
    - relation: requires
      repository: tmux-tools
      record: PRD-261112-2108-01
      clause: p2-selection
    - relation: requires
      repository: tmux-tools
      record: PRD-261112-2108-01
      clause: p3-placement
    - relation: requires
      repository: tmux-tools
      record: PRD-261112-2108-01
      clause: p4-registration
    - relation: requires
      repository: tmux-tools
      record: PRD-261112-2108-01
      clause: p6-state
    - relation: requires
      repository: tmux-tools
      record: PRD-261112-2108-01
      clause: p7-other-verbs
    - relation: requires
      repository: tmux-tools
      record: PRD-261112-2108-01
      clause: p8-tests
    - relation: requires
      repository: tmux-tools
      record: PRD-261107-0825-01
      clause: p6-host-state
    - relation: requires
      repository: tmux-tools
      record: PRD-261107-0825-01
      clause: p9-orca
    - relation: requires
      repository: tmux-tools
      record: PRD-261109-2223-01
      clause: p7-other-verbs
    - relation: requires
      repository: tmux-tools
      record: PRD-261109-2223-01
      clause: p6-state
---

# Rex follow-ups

## Problem Statement

On Rex, a wait on a Claude pane can end while the main session still works, because a subagent's record decides Host state. Every wait poll reads the full scrollback. A pane in another Rex session cannot be reached, and `kill` on such a pane deletes its record and leaves the block running. Callers read the resume handle from the screen. Test and build panes report no status, so Rex and Herdr do not show their progress.

## Outcome and scope

tmux-tools takes Rex Host state from the main record, polls cheaply while Host state decides, addresses every block by its own session, reports the Resume command, and makes `launch` and `execute` panes report their status. `wait-idle` and `prompt` gain host-neutral wait intents (`--for turn|text`), and the agent-driving skills in repository `claude` move to them. This PRD owns these changes, their tests, and their release, including the P2.8 skill edits in repository `claude` (maintainer decision 2026-12-12); claude:PRD-261108-0235-01 keeps every other harness change. Revised Rex rules live in their owning PRD-261112-2108-01 clauses (P2.3, P6.2, P6.6–P6.8, P7.5).

## Required behavior

### P1 — Definitions

- **Main record:** the `program_status` record of a Rex block that has no `id`.
- **Subagent record:** a `program_status` record that has an `id`.
- **Resume command:** the `command` array of the block's `program_resume_records` record with `chosen: true`, whether or not Rex trusts it.
- **Status report:** an OSC 7501 sequence that a tmux-tools wrapper writes for the command it runs.
- **Host state hold:** a terminal Host state (`idle`, `done`, or `blocked`) holds when every Host state read for the stable time (`--ready-stable-seconds`, default 2.0 s) gives a terminal state with the same start time (on Rex, the Main record's `updated_at`) and no Subagent record is `working`. Any other read starts the hold again. The wait polls during the hold. A wait that times out during the hold reports a timeout.

`CONTEXT.md` is updated: Host state, Turn observation, and Keep-alive wrap name the revised rules; Main record, Subagent record, Resume command, Status report, and Host state hold are minted.

### P2 — Wait intents and done from the main record

1. Rex Host state, `host_word`, submit confirmation, Turn observation, and the settle step follow PRD-261112-2108-01 P6.2 and P6.6–P6.8. In the shared wait loop, Host state `working` that comes only from a Subagent record does not count as Turn observation.
2. `wait-idle` and `prompt` gain `--for turn|text` and `--fallback-until <regex>`. Without `--for`, behavior is unchanged (PRD-261107-0825-01 P6.2).
3. `--for turn` waits for the agent's turn to end, on every host:
   - Host state `working` keeps the wait. `idle`, `done`, or `blocked` ends it only when it passes the Host state hold (P1). A `blocked` end reports `blocked`. The result's `host_state` is the last read of the hold.
   - When Host state is `null` and no Host state was seen in this wait: with `--fallback-until`, only a debounced match of that regex ends the wait, and a quiet screen never ends it; without it, the Surface's Readiness decides, and an `unknown` screen keeps waiting; with `--idle-seconds`, Idle detection may also end the wait while the screen is `unknown`, never while it is `busy`.
   - After Host state was seen once in a wait, a later `null` keeps the wait. A failed Host state read is an error, not `null`.
   - In `prompt`, a terminal Host state ends the settle only when the Main record was updated after the send, no Subagent record is `working`, and the state passes the Host state hold (PRD-261112-2108-01 P6.8). A stale terminal state keeps the wait; seeing `working` first is not required.
4. `--for text --until <regex>` ends only on a debounced match of the regex, or the timeout, on every host. Host state neither ends nor extends it.
5. These combinations exit 1 before any transmission: `--for turn` with `--until`; `--for turn` with both `--fallback-until` and `--idle-seconds`; `--for text` without `--until`, or with `--idle-seconds` or `--fallback-until`; `--fallback-until` without `--for turn`. An option counts as given only when it is on the command line, as Clap reports it, not when it comes from a default.
6. `--format json` of `wait-idle` and `prompt` reports `completion_source`: `host_state`, `fallback_regex`, `surface`, `screen_idle`, `text`, or `timeout`. `host_state` in the result is the snapshot that ended the wait, not a new read.
7. On Rex, while Host state decides, a poll reads only `program_status`. No capture and no `size` call are made at that poll, and that time does not count as quiet time. When the wait ends or times out, one capture gives `final_capture`. Other hosts keep their poll reads.
8. The skills in repository `claude` that drive agent panes (claude-cli, codex-developer, codex-researcher, and deepseek-developer in `user/skills/` and `codex/skills/`; claude-developer and claude-researcher in `codex/skills/`; and the "Completion and emergency bound" section of `multi-agent-plan-implementation/references/developer-driver-contract.md` in both trees, which these drivers follow) use the same command lines on every host: turn waits use `--for turn --fallback-until <the skill's existing ready regex>` with no `--idle-seconds`; startup and marker waits use `--for text --until <regex>`. No skill text names a host.

### P3 — Block addressing and lookup

1. Every `rex` call that names a block passes `-s <block id>` (PRD-261112-2108-01 P2.3).
2. A lookup of one block (whether it exists, its session) is `rex block inspect -s <block> <block> --json`, which gives `session_id`. A check of one registered name's Pane record uses this lookup: a `not found` answer makes the record `dead`; any other failure counts as an incomplete listing for that name (PRD-261107-0825-01 P4.5). A block id given as a Target that no session has makes the verb exit 1, in every output format, with stderr that names the block id as not found. `rex ls` and `rex block ls` are read only for the `list` listing (PRD-261112-2108-01 P4.3) and the P4.4 ambiguous-create recovery of PRD-261112-2108-01.
3. A new block's session falls back to the calling block's session, read with the P3.2 lookup of `REX_BLOCK` (PRD-261112-2108-01 P3.1).
4. The Rex backend needs `api_revision` 37 or higher for every verb (PRD-261112-2108-01 P6.5). One-block lookups have no listing fallback.

### P4 — Resume command

1. `status --format json` and `kill --format json` report `resume_command`: the Resume command, or `null` when there is no chosen record or the read fails. A failed read never fails `status`.
2. `kill` reads the Resume command before it closes the block. A failed read gives `null` and never stops the kill.
3. On tmux, Orca, and Herdr, `resume_command` is `null`. The concise outputs do not change.

### P5 — Status report from launch and execute

1. On every host, the `launch` command text and the `execute` wrapper write a Status report `state=working:app=tmux-tools` before the command. After the command, they write `state=done:app=tmux-tools` when the exit code is 0, else `state=error:app=tmux-tools`. Both end reports carry `msg` = base64 of `exit <rc>`.
2. The sequence is `ESC ] 7501 ; <pairs> ESC \`, written with `printf`. The `launch` text is `printf <working>; (<cmd>); rc=$?; printf <done|error>`, followed by `; exec $SHELL` on tmux, Rex, and Herdr (Keep-alive wrap). On Orca it has no `exec $SHELL`, because the login shell that runs `--command` stays (PRD-261107-0825-01 P9.9).
3. A Status report `working` always counts as Host state for a wait. A Status report `done` or `error` counts only when it was updated after that wait started; an older one is ignored and the wait decides as if Host state were `null`. A Status report never makes delivery guaranteed and never confirms a submit or counts as Turn observation. Records of agents keep the PRD-261107-0825-01 P6.2 rule. A Status report is told apart by `app=tmux-tools`. On a host that reads Host state from OSC 7501 and whose status read does not give `app`, `launch` and `execute` write no Status report; today this can apply only to Herdr. [OPEN: herdr-app]
4. `launch --bare` writes no Status report. The `execute` markers, its exit-code report, and its completion rule do not change.

### P6 — Delivery order and release

1. Delivery order: P2.1–P2.7, then P3, then P4, then the Host state hold (P1, P2.3), then P5 and the P6.2 release; P2.8 starts after that release is installed.
2. The release is the next minor version. README states the Main-record rule, the wait intents (P2.2–P2.6), the Host state hold, the Rex poll rule (P2.7), `resume_command`, and the Status report.

## Codebase fit

- Reuse: `RexHost::status_records`, `Pending::observe`, `host_state_since`, `block_call`, `exec` (`core/src/host/rex.rs`); the wait loop in `core/src/idle.rs`; `wrap_keep_open` (`src/cmd/launch.rs`); `wrap_command` (`src/cmd/execute.rs`); `StatusJson` (`src/cmd/status.rs`); `KillJson` (`src/cmd/kill.rs`); `tests/contract/fake_rex.py` and `tests/contract/rex.rs`.
- Conventions: `CONTEXT.md`; PRD-261107-0825-01 (Host port, P9.13 null rule); PRD-261112-2108-01 (Rex backend).
- New homes: none. The wait-loop change stays in `core/src/idle.rs` behind the Host port; the P2.8 skill changes are in the P2.8 skill directories of repository `claude`.
- Planned-record dependencies: the `requires` references in frontmatter.
- Active-plan overlaps: none in this repository. The `claude` repository changes the `rex` kill guard and the Rex SessionStart note (PRD-261108-0235-01 P5) in another session; this PRD does not edit either.

## Contracts

### Business entities

None.

### External contracts

- **Rex Host state** — PRD-261112-2108-01 P6.2 as revised: the Main record decides; any Subagent record in `working` makes Host state `working`; `host_word` is the Main record's raw `state`, or `working` when a Subagent record decided.
- **Submit and Turn observation** — PRD-261112-2108-01 P6.6 and P6.7 as revised: only the Main record counts.
- **Rex calls used** — every call that names a block adds `-s <block id>`; new: `rex block inspect -s <block> <block> --json`; `rex block call -s <block> -b <block> program_resume_records`.
- **JSON results** — `status --format json` and `kill --format json` gain `resume_command: string[] | null`.
- **Status report** — OSC 7501 pairs `state=working|done|error`, `app=tmux-tools`, and `msg` (base64 of `exit <rc>`, end reports only), written by the `launch` Keep-alive wrap and the `execute` wrapper on every host.
- **Wait options** — `wait-idle` and `prompt`: `--for turn|text`, `--fallback-until <regex>`; P2.5 rejections exit 1; JSON gains `completion_source` (P2.6); every Host state end passes the Host state hold, whose length is `--ready-stable-seconds`.
- **Skill contract (repository `claude`)** — P2.8.

## Verification and release

1. The default suite passes. Fake-`rex` cases: a Subagent record in `working` keeps a wait open after the Main record reports `idle`; the wait ends when the Subagent record clears; a background Subagent record after the send neither confirms a submit nor counts as Turn observation; a poll that Host state decides makes no capture and no `size` call; a block in another session is captured, prompted, and killed through `-s`; `resume_command` from an untrusted chosen record; `kill` with a failing resume read still closes the block; the `launch` and `execute` text sent carries the Status report sequences, and a non-zero exit gives `state=error` with `msg` = base64 of `exit <rc>`; `launch --bare` sends no Status report; a one-block lookup calls `rex block inspect` and no `rex ls` or `rex block ls`, and an inspect `not found` for a block id exits 1 in every output format with stderr that names the block id as not found; `api_revision` 36 makes every verb exit 1 with `rex api revision 36 is older than 37` and no `rex` call other than `server status` (`claude-teams` fails open with that reason); `status` with a failing resume read reports `resume_command: null`.
2. `TMUX_TOOLS_LIVE_REX=1` adds: a Claude pane with a background subagent, where `wait-idle` ends only after the subagent ends; a Claude pane whose background subagent waits on its own background shell job, where `wait-idle --for turn` ends only after the subagent ends in 10 of 10 runs; `kill` of a Claude pane reports a `resume_command` that holds `--resume <uuid>`; a `launch` block shows `working`, then `done`, in `program_status`; a pane in another Rex session is captured and killed.
3. Live checks before release: on Herdr, a `launch` pane reports `working`, then `done` when `hc get` gives `app`, and its launch text carries no Status report otherwise; on Orca, the result is recorded in README (status shown, or ignored without visible text); on tmux, the Status report leaves no visible text in `capture`.
4. Fake-host cases for P2: the same screen match during `working` ends `--for text` but not `--for turn`; `done` without the text does not end `--for text`; a `null` host with `--fallback-until` ends on the regex and a quiet screen without it times out; Host state followed by `null` keeps the wait; a failed status read errors; each P2.5 combination exits 1 before any send; calls without `--for` behave as before; `completion_source` and `host_state` come from the ending snapshot; an older wrapper `working` keeps a wait and an older `done` does not end it; a wrapper `done` written after the send gives `submit: accepted`, is not a Turn observation, and does not make delivery guaranteed; a spawn with only `REX_BLOCK` set lands in the calling block's session; Host state hold: a fake-`rex` read sequence that replays a subagent's background job end (Main `working` and a Subagent record `working`; one read of only Main `done`; Main and Subagent `working`; Main `done` held) ends `--for turn`, a wait without `--for`, and the `prompt` settle only on the held final `done`; a terminal state that holds ends the wait after the stable time and not before; a changed Main `updated_at` during the hold starts it again; `--ready-stable-seconds 0` ends on the first terminal read.
5. A driven claude-cli run and a codex-researcher run on Rex complete with the P2.8 command lines, and the same skill text runs on tmux.

Rollback is reverting the release and the skill commit.

## Out of Scope

- Waiting on Rex `program_status_changed` events; PRD-261112-2108-01 P6.6 "No event stream is read" stays.
- `idempotency_key` for creates; `rex run --keep-open` with the real exit code; resume rules for wrapped lead sessions; an "Agent panes" picker in the Rex config.
- The `rex` kill guard and the Rex SessionStart note (repository `claude`, another session).

## Open Questions

### herdr-app

Does Herdr's `hc get` status give the reporting program's `app`? If not, Herdr panes get no Status report (P5.3). · contracts/integrations · resolve-by: during-triage · owner: implementer

## Dimension Scan

| Dimension | Verdict | Citation |
|---|---|---|
| problem/success | decided | Problem Statement; Verification and release |
| scope boundary | decided | Outcome and scope; Out of Scope |
| domain terms | decided | P1 |
| architecture shape | n/a | brownfield — Host port of PRD-261107-0825-01 ratified; no new boundary |
| stack | n/a | brownfield — `rex` CLI and control API only |
| data/schema | n/a | no persistent shape changes; Pane record unchanged |
| contracts/integrations | decided | Contracts |
| UX (if UI) | decided | P5 (Rex and Herdr status indicators) |
| testing/seams | decided | Verification and release; PRD-261112-2108-01 P8 seam |
