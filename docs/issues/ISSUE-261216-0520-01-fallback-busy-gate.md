---
id: ISSUE-261216-0520-01
kind: issue
category: bug
status: in-progress
claimed_by: implement-issue@agentmac
claimed_at: 2026-12-16T08:07:44Z
brief_contract: agent-brief.v3
context: tmux-tools
summary: with Host state null, a --fallback-until match counts only on polls where the Surface's busy_regex does not match; Claude's rich surface gets its native busy pattern; released as 0.12.1
terms: [Host state, Surface, busy_regex, Turn observation, Validated version]
contract:
  schema: planning-contracts.record.v1
  clauses:
    - id: acceptance
      heading: Agent Brief
  references:
    - relation: requires
      repository: tmux-tools
      record: PRD-261212-0226-01
      clause: p2-done
    - relation: requires
      repository: tmux-tools
      record: PRD-260918-0323-01
      clause: p8-smoke
    - relation: requires
      repository: tmux-tools
      record: PRD-260918-0323-01
      clause: p3-state
    - relation: requires
      repository: tmux-tools
      record: PRD-260918-0323-01
      clause: p5-interrupt
    - relation: requires
      repository: tmux-tools
      record: ADR-260919-0146-01
      clause: claude-rich-launch
---

## Agent Brief

**Outcome and scope:** A `--for turn --fallback-until` wait with Host state `null` no longer ends on a ready line that is still on screen from the previous turn while the agent shows its busy text. Claude's built-in `rich` surface ships a validated `busy_regex`, and a plain `prompt` on a surface with only a `busy_regex` still ends by Idle detection. The fix is released as 0.12.1 and installed.

**Required sources:** PRD-261212-0226-01 `p2-done` (P2.3, second bullet: the fallback match counts only on polls where the Surface's `busy_regex` does not match); PRD-260918-0323-01 `p8-smoke` (a built-in pattern is measured by the smoke and stamped with the agent version), `p3-state` (the classifier every consumer uses), and `p5-interrupt` (interrupt gating by pane state); ADR-260919-0146-01 `claude-rich-launch` item 4 (what the smoke measures for claude `rich`).

**Current observable:** On host `tmux`, `tmux-tools prompt --target <claude pane> "<text>" --for turn --fallback-until '(✓ done|⏸ waiting) \| 🤖' --format json` can end with `completion_source: fallback_regex` while the turn still runs: the previous turn's `✓ done | 🤖 …` line stays on screen for more than `--ready-stable-seconds` after the send, and `output_since_prompt` has no reply. `turn_observed` is `false` on every Claude run on tmux.

**Required change:**
- In the `--for turn --fallback-until` path, a poll on which the resolved Surface's `busy_regex` matches does not count as a fallback match and starts the debounce again. With no `busy_regex`, behavior is unchanged.
- The built-in claude `rich` surface gets `busy_regex = (?m)· esc to interrupt(?: · [^·\n]*)*\s*$` (it matches the footer in bypass mode, `… · esc to interrupt`, and in plan mode, `… · esc to interrupt · ← for agents`) and no `ready_regex`. The pattern applies through the P3 classifier to every consumer: Readiness, Idle detection suppression, P5 `interrupt`, and Turn observation. The flat surface stays without patterns.
- The P8 smoke (`src/bin/tt-vendor-smoke.rs`) measures the `rich` `busy_regex` per ADR-260919-0146-01 `claude-rich-launch` item 4. The full smoke for claude `rich` passes on the installed claude before `validated_version` is re-stamped with that version. A failing smoke blocks the release and returns the issue to the maintainer; the pattern is not changed.
- `prompt` without `--for` and `--until` falls back to Idle detection when the resolved surface has no `ready_regex` and the capture is not `busy`, as `wait-idle` does (ADR-260919-0146-01: a `Busy` classification suppresses Idle detection). A surface with a `ready_regex` keeps today's `prompt` rule.
- README states the gate in the wait-intent text (`--for turn` with `--fallback-until`) and the revised `prompt` Idle detection rule.
- Version 0.12.1. Install with `cargo install --path .` only after the default suite passes on the release revision.

**Acceptance:**
- [ ] Given a fake-TUI pane on tmux whose surface has a `busy_regex`, showing the ready line together with the busy text for longer than the stable time and then the ready line alone, when `prompt --for turn --fallback-until <ready regex> --format json` runs, then it ends no sooner than `--ready-stable-seconds` after the busy text is gone, with `completion_source: fallback_regex` and `turn_observed: true`, observable at the `prompt` JSON.
- [ ] Given the same pane with a surface that has no `busy_regex`, when the same command runs, then it ends after the stable time while the busy text still shows, as before, observable at the `prompt` JSON.
- [ ] Given the change, when `wait-idle --for turn --fallback-until <ready regex>` runs in the first scenario, then it ends no sooner than `--ready-stable-seconds` after the busy text is gone, observable at the `wait-idle` JSON.
- [ ] Given a fake-TUI pane on tmux whose surface has a `busy_regex` and no `ready_regex`, showing the busy text and then a static screen without it, when `prompt` runs without `--for` and `--until`, then it does not end while the busy text shows and ends by Idle detection after the screen is static without it, observable at the `prompt` JSON.
- [ ] Given the existing default suite, when it runs on the release revision, then it passes, observable at `cargo test --workspace --features test-fixtures`.
- [ ] Given the P8 smoke run for claude `rich` on the installed claude, when it completes, then every `rich` check passes (not on the alternate screen; bracketed paste, quit hazard, and resume; the busy pattern matches during a turn and not at idle), and `validated_version` names that claude version, observable in the smoke output and `core/src/agents/builtin.rs`.
- [ ] Given the install, when `tmux-tools --version` runs, then it shows 0.12.1, observable at the CLI.

**Verification and release:** The closing report records the default suite result, the P8 smoke result, and the installed version. Rollback reverts this issue's commits and reinstalls 0.12.0.

**Out of scope:** Host-state paths on Rex, Herdr, and Orca; any other code change to `--for turn` without `--fallback-until`; skill text in repository `claude`; the user `~/.config/tmux-tools/agents.toml` and `examples/claude-statusline/`; the status-line and hook scripts; busy patterns for agents other than claude.

## Context Pack — canonical at claim (2026-12-16T08:07:44Z)

**Contract approval:** `claim-20261216T080744Z` · canonical · revision check complete

**Issue binding:** `tmux-tools:ISSUE-261216-0520-01` · revision `5efd78fb86497643c1db93c4503f4e95df6b7e78` · sha256 `0050416c990d63a8bb1b44767710226ba7e38030be8ae2d1b7e769df09d8546c`

**Required source objects:**
- `tmux-tools:PRD-261212-0226-01#p2-done` · revision `6b93fa15b34b874cfb5c876bf8b6b968a173d44c` · sha256 `2f228442d06e2ee7949743d1bfd3f088e7e57082f9f4074315534a08d1b16051` · `objects/2f228442d06e2ee7949743d1bfd3f088e7e57082f9f4074315534a08d1b16051.md`
- `tmux-tools:PRD-260918-0323-01#p8-smoke` · revision `6b93fa15b34b874cfb5c876bf8b6b968a173d44c` · sha256 `e073a2a24ce3b5d9f9a1da38858e4f693c2f3ed2ce9a45c7698f024c39ca8bb2` · `objects/e073a2a24ce3b5d9f9a1da38858e4f693c2f3ed2ce9a45c7698f024c39ca8bb2.md`
- `tmux-tools:PRD-260918-0323-01#p3-state` · revision `6b93fa15b34b874cfb5c876bf8b6b968a173d44c` · sha256 `5a416456cdbf417d93cf1cf17af464fbffe97c0511e3dcac6f472eb9ac9d0435` · `objects/5a416456cdbf417d93cf1cf17af464fbffe97c0511e3dcac6f472eb9ac9d0435.md`
- `tmux-tools:PRD-260918-0323-01#p5-interrupt` · revision `6b93fa15b34b874cfb5c876bf8b6b968a173d44c` · sha256 `93a3ad0c6dbb6f2d5d789705ce3553cc2e325ea347ea6a1a55d50b4a9766297c` · `objects/93a3ad0c6dbb6f2d5d789705ce3553cc2e325ea347ea6a1a55d50b4a9766297c.md`
- `tmux-tools:ADR-260919-0146-01#claude-rich-launch` · revision `6b93fa15b34b874cfb5c876bf8b6b968a173d44c` · sha256 `cff22f618ced30fbd3b0c05b7973df97382a5168dbc0fac4243ee4b912485c7f` · `objects/cff22f618ced30fbd3b0c05b7973df97382a5168dbc0fac4243ee4b912485c7f.md`

**Bundle manifest:** `.planning-contracts/bundles/ISSUE-261216-0520-01/manifest.json`

**Test seam:** `prompt` and `wait-idle` `--format json` (`completion_source`, `turn_observed`) on a fake-TUI tmux pane; `tt-vendor-smoke` output and `core/src/agents/builtin.rs` `validated_version`; `tmux-tools --version`

## Repair Notes

- kind: decision
- Attempt: claimed_by `implement-issue@agentmac`, claimed_at `2026-12-16T07:35:04Z`; ROUTE: claude — deepseek-suspended; TDD: red-green at `prompt`/`wait-idle` `--format json` on a fake-TUI tmux pane.
- Environment context: /tmp/claude-cli-env-tmux-fallback-busy-gate.md sha256=e2c4fb8ca81e2b5f80ce53b3d795558e7776207bb99096277edd28cbea926db5
- WIP: branch `wip/ISSUE-261216-0520-01-20261216T075833Z`, commit `72a35d06b3ca44776b8a0c8d0aeda637ccc67776` (fallback busy gate, `prompt` Idle rule, rich `busy_regex`, smoke changes, README, four fake-TUI tests, 0.12.1 bump; `validated_version` not re-stamped; not installed; not reviewed).
- Failed check: P8 smoke `tt-vendor-smoke claude.rich` on claude 2.1.348 — `declared busy_regex never matched a generating frame within 90s` (two runs). Expected: the `busy_regex` matches during a turn. The smoke starts `rich` with the default access profile `--permission-mode plan`; in plan mode the turn footer is `⏸ plan mode on (shift+tab to cycle) · esc to interrupt · ← for agents`, so the end anchor in `(?m)· esc to interrupt\s*$` does not match. All other `rich` checks pass.
- Maintainer choice: the claude `rich` `busy_regex` in the brief and ADR-260919-0146-01 `claude-rich-launch` item 4 consequence. Competing outcomes: (a) drop the end anchor, `· esc to interrupt`; (b) allow the suffix, `(?m)· esc to interrupt( · ← for agents)?\s*$`; (c) another pattern. The brief forbids changing the pattern in the run, so the chosen pattern updates the brief and the approval before resume.
- Resume phase: after the decision and reapproval, restore the WIP commit, set the chosen pattern, re-run the P8 smoke for claude `rich` and re-stamp `validated_version`, then integrated review, full suite, and release install.

## Triage Notes
