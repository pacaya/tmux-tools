---
id: ISSUE-261114-0816-01
kind: issue
category: bug
status: done
claimed_by: implement-issue@agentmac
claimed_at: 2026-12-23T04:50:16Z
brief_contract: agent-brief.v3
context: tmux-tools
summary: capture --lines 0 gives the visible screen on every host, instead of an empty result on tmux, Herdr, and Orca
terms: [Host, Target]
contract:
  schema: planning-contracts.record.v1
  clauses:
    - id: acceptance
      heading: Agent Brief
  references:
    - relation: requires
      repository: tmux-tools
      record: PRD-261109-2223-01
      clause: p5-io
---

## Agent Brief

**Outcome and scope:** `capture --lines 0` gives the visible screen of the target pane on every host. This issue changes the result on tmux, Herdr, and Orca; Rex already gives it.

**Required sources:** PRD-261109-2223-01 P5 item 1 (Herdr `--lines 0`).

**Current observable:** On tmux, Herdr, and Orca, `tmux-tools capture --target <pane> --lines 0 --format json` exits 0 with `"output": ""` and `"lines": 0`. Raw and concise formats print nothing.

**Required change:**
- On tmux, Herdr, and Orca, `capture --lines 0` gives the same text as `capture` with no `--lines` and no `--all`, in every format.
- The README `capture` row and the `capture --lines 0` item in SKILL.md state that `--lines 0` gives the visible screen.
- The `capture --lines 0` step of the `full_smoke` integration test, which requires an empty result, is changed to require the new result.

**Acceptance:**
- [ ] Given a tmux pane whose visible screen shows a known marker line, when `capture --target <pane> --lines 0` runs in `json`, `raw`, and `concise` format, then each output contains the marker line and equals the output of `capture --target <pane>` in the same format. Observable at the CLI in the tmux integration test.
- [ ] Given a Herdr terminal and an Orca terminal that each show a known marker line, when `capture --target <pane> --lines 0 --format json` runs, then `output` contains the marker line, and `output` and `lines` equal those of `capture --target <pane> --format json`. Observable at the CLI in the tests that use the fake Herdr and fake Orca CLIs.
- [ ] Given the change, when the existing checks of `capture --lines N` with N > 0, of `capture --all`, and of `capture --lines 0` on Rex run, then they pass with no edits. Observable at `cargo test --workspace --features test-fixtures`.
- [ ] Given the change, when the README `capture` row and SKILL.md are read, then both state that `--lines 0` gives the visible screen, and neither states that it returns 0 lines. Observable in `README.md` and `SKILL.md`.

**Verification and release:** `cargo test --workspace --features test-fixtures` passes. No separate release; the change ships with the next tmux-tools release.

**Out of scope:** the Rex `--lines 0` result and the README Rex section; `--lines N` for N > 0 (Rex: ISSUE-261222-0749-01); `--all`; the no-scrollback notice.

## Context Pack — canonical at claim (2026-12-23T04:50:16Z)

**Contract approval:** `claim-20261223T045016Z` · canonical · revision check complete

**Issue binding:** `tmux-tools:ISSUE-261114-0816-01` · revision `cd67cca745a7782dfb3c832d65671d2c8654810f` · sha256 `e4610b23ef65191ac7b99b1685e9cd44cbcd5a6d7f0d81c4f291b3d98f5c43c0`

**Required source objects:**
- `tmux-tools:PRD-261109-2223-01#p5-io` · revision `3c70a00a796c159c9995cd3850965009cb1a71da` · sha256 `250ba4cc552405f78a1c4de7091c19dacf45dfdcc6db2057a3ffa1e151669b05` · `objects/250ba4cc552405f78a1c4de7091c19dacf45dfdcc6db2057a3ffa1e151669b05.md`

**Bundle manifest:** `.planning-contracts/bundles/ISSUE-261114-0816-01/manifest.json`

**Test seam:** stdout and exit code of `capture` at the CLI, in the tmux integration test and in the tests that use the fake Herdr and fake Orca CLIs

## Code Review

Outcome: ACCEPTED — no findings

## Triage Notes

## Resolution

- Commit: `fix: capture --lines 0 gives the visible screen on tmux, Herdr, and Orca, as it does on Rex (ISSUE-261114-0816-01)`
- ROUTE: claude — deepseek-suspended (code-primary bug fix); TDD: red-green at the `capture` CLI seam.
- Review: Claude and Codex reviewers, no findings; no correction batch. Outcome ACCEPTED.
- Mutation check: `full_smoke` and the new Herdr and Orca `--lines 0` tests fail without the fix and pass with it.
- Suite: `cargo test --workspace --features test-fixtures` — PASS, 642 passed, 0 failed.
- Environment context: none
- Date: 2026-12-23
