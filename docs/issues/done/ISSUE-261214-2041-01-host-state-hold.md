---
id: ISSUE-261214-2041-01
kind: issue
category: bug
status: done
claimed_by: implement-issue@agentmac
claimed_at: 2026-12-14T21:02:46Z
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

## Context Pack — canonical at claim (2026-12-14T21:02:46Z)

**Contract approval:** `claim-20261214T210246Z` · canonical · revision check complete

**Issue binding:** `tmux-tools:ISSUE-261214-2041-01` · revision `cb7d727363ea7d12a34305b39f624867ad862e12` · sha256 `3675da599ba1de99eb748dde0d649ce827e623055d38bd74fb9b7b1981bc97f0`

**Required source objects:**
- `tmux-tools:PRD-261107-0825-01#p6-host-state` · revision `1a71d52c837310cabc22a180b34088080543ed51` · sha256 `de773a5fb98dbd9ec84e6659396054148c05595eb6c27ab1ec47d25faad28837` · `objects/de773a5fb98dbd9ec84e6659396054148c05595eb6c27ab1ec47d25faad28837.md`
- `tmux-tools:PRD-261112-2108-01#p6-state` · revision `1a71d52c837310cabc22a180b34088080543ed51` · sha256 `7c29da11919d926011df122e26a60cbc8e0c5135c2d4a1d649114b95e147ebf9` · `objects/7c29da11919d926011df122e26a60cbc8e0c5135c2d4a1d649114b95e147ebf9.md`
- `tmux-tools:PRD-261112-2108-01#p8-tests` · revision `1a71d52c837310cabc22a180b34088080543ed51` · sha256 `f7102c0030dc591e4e076dd53421ebefc580298b4f3d957455311ea547996684` · `objects/f7102c0030dc591e4e076dd53421ebefc580298b4f3d957455311ea547996684.md`
- `tmux-tools:PRD-261212-0226-01#contracts` · revision `1a71d52c837310cabc22a180b34088080543ed51` · sha256 `3408e799986d5c915c853871ed30d70d4e0268129556c710cf5095871b878104` · `objects/3408e799986d5c915c853871ed30d70d4e0268129556c710cf5095871b878104.md`
- `tmux-tools:PRD-261212-0226-01#p1-definitions` · revision `1a71d52c837310cabc22a180b34088080543ed51` · sha256 `99af1a6163df7440968dc1348aa5ccd82b16e1c5397692f6305eb98f47f2f11b` · `objects/99af1a6163df7440968dc1348aa5ccd82b16e1c5397692f6305eb98f47f2f11b.md`
- `tmux-tools:PRD-261212-0226-01#p2-done` · revision `1a71d52c837310cabc22a180b34088080543ed51` · sha256 `8f256f45f68c47bc31f54421a2e8fd08b9921a8b3f2bcb8b740a8f24cd6442da` · `objects/8f256f45f68c47bc31f54421a2e8fd08b9921a8b3f2bcb8b740a8f24cd6442da.md`
- `tmux-tools:PRD-261212-0226-01#verification` · revision `1a71d52c837310cabc22a180b34088080543ed51` · sha256 `1837a46071dc94a3081a1fc9da228012f9705b9c4b488d70d7a23062ec924925` · `objects/1837a46071dc94a3081a1fc9da228012f9705b9c4b488d70d7a23062ec924925.md`

**Bundle manifest:** `.planning-contracts/bundles/ISSUE-261214-2041-01/manifest.json`

**Test seam:** tmux-tools CLI `wait-idle --format json` and `prompt --format json` against `tests/contract/fake_rex.py` and its call log, a fake Herdr `hc`, and the `TMUX_TOOLS_LIVE_REX=1` live suite

## Code Review

Review: `issue-261214-2041-01-code-review-20261214-213512.md` — Outcome: ACCEPTED

## Resolution

- Commit: `fix: a terminal Host state ends wait-idle and the prompt settle only after the Host state hold, so a short Main done at a subagent's background-job end no longer ends a wait early (ISSUE-261214-2041-01)`
- Route: `claude — deepseek-suspended` (code-primary behavior fix with tests; Opus, effort medium). Correction batch on the same route with a new worker.
- TDD: red-green at `wait-idle --format json` / `prompt --format json` (fake `rex` call log, fake Herdr `hc`).
- Review: dual review (Claude, Codex) — 2 MEDIUM findings (timeout during the hold; live check lacked scenario evidence), both fixed in one correction batch and verified by both reviewers. Outcome: ACCEPTED.
- Suite: `cargo test --workspace --features test-fixtures` — PASS, 627 passed, 0 failed.
- Live: `TMUX_TOOLS_LIVE_REX=1 cargo test --features test-fixtures --test integration rex_live_contract_suite` — P1 Host state hold 10 of 10 runs passed (each run saw 58–69 Subagent `working` reads before the wait ended and 0 after); other live cases passed; no block left.
- Environment context: /tmp/claude-cli-env-rex-follow-ups.md sha256=ef2b744601ecc407242f2d01ba89d3293a0c20ea53021fee0b87a46b6d6cb107
- Date: 2026-12-14
