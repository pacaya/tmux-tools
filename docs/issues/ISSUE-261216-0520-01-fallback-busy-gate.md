---
id: ISSUE-261216-0520-01
kind: issue
category: bug
status: ready-for-agent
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
- The built-in claude `rich` surface gets `busy_regex = (?m)· esc to interrupt\s*$` and no `ready_regex`. The pattern applies through the P3 classifier to every consumer: Readiness, Idle detection suppression, P5 `interrupt`, and Turn observation. The flat surface stays without patterns.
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

## Triage Notes
