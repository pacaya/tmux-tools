---
id: ISSUE-261222-0718-01
kind: issue
category: enhancement
status: needs-triage
brief_contract: agent-brief.v3
context: tmux-tools
terms: [Agent profile, Surface, busy_regex, Floor, Validated version]
summary: the built-in agy surface declares resume, a busy pattern, a measured floor and a Validated version, and the docs describe agy plan mode correctly
contract:
  schema: planning-contracts.record.v1
  clauses:
    - id: acceptance
      heading: Agent Brief
  references:
    - relation: requires
      repository: tmux-tools
      record: PRD-260918-0323-01
      clause: p2-surface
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
      record: PRD-260918-0323-01
      clause: p6-resume
    - relation: requires
      repository: tmux-tools
      record: PRD-260918-0323-01
      clause: p8-smoke
    - relation: requires
      repository: tmux-tools
      record: PRD-260801-0656-01
---
## Agent Brief

**Outcome and scope:** The built-in `agy` `default` surface declares its resume syntax, a `busy_regex`, its paste and interrupt behavior, a Floor, and a Validated version, all measured on the installed `agy` CLI. README.md and SKILL.md describe its access modes as they are.

**Required sources:** PRD-260918-0323-01 P2 (surface fields), P3 (Pane state), P5 (interrupt), P6 (resume), P8 (measurement and stamp); PRD-260801-0656-01 § Floor: per surface, in the registry.

**Current observable:** `spawn-agent agy --resume <id>` has no resume syntax to use. `agy` ships only a `ready_regex` and takes the default 58×16 floor. The docs say that `agy` has no interactive read-only mode, but `agy --mode plan` exists.

**Required change:**
- The surface maps `--resume <id>` to `agy --conversation <id>` and accepts only a canonical UUID.
- The surface declares a `busy_regex` that matches the footer line starting with `esc to cancel`, and not the same words elsewhere on the screen. The footer of an approval prompt starts with the same words and also shows `⚑`; the pattern does not match it, so an approval prompt stays `unknown` and Idle detection still ends `wait-idle`.
- The surface declares the measured bracketed-paste capability, the interrupt key, and whether that key quits an idle `agy`.
- `min_cols` and `min_rows` are one step above the smallest size at which `ready_regex` still matches on the live CLI. PRD-260801-0656-01 § Floor lists the `agy` `default` floor and its measurement version. If an `agy` axis is larger than the 58×16 default, the default takes that axis, as that section defines it.
- `tt-vendor-smoke` checks `agy.default` under P8, and `validated_version` records the version that passed.
- README.md, SKILL.md, and the `agy` comments in the built-in registry state that `--mode plan` asks for approval before it acts and does not block writes, so `agy` still has no `read-only` access profile. README.md states the new floor.

**Acceptance:**
- [ ] Given a canonical UUID, when `spawn-agent agy --resume <uuid>` runs against a stub `agy`, then the stub receives `--conversation <uuid>`, observable in the stub's recorded arguments.
- [ ] Given `--resume not-a-uuid`, when `spawn-agent agy` runs, then it exits non-zero and `tmux-tools list` shows no new pane.
- [ ] Given a tmux pane on the `agy` surface that shows an unchanged screen with the `esc to cancel` footer, when `wait-idle --idle-seconds 1 --timeout 4 --format json` runs, then it reports `completion_source: timeout`.
- [ ] Given the same pane with the `? for shortcuts` footer and a conversation line above it that starts with `esc to cancel`, when `wait-idle --format json` runs, then it reports `reason: ready_matched`.
- [ ] Given a tmux pane on the `agy` surface that shows an unchanged approval prompt whose footer starts with `esc to cancel` and shows `⚑ 1 needs you`, when `wait-idle --idle-seconds 1 --timeout 10 --format json` runs, then it ends with `completion_source: screen_idle` before the timeout.
- [ ] Given an `agy` pane one column or one row below the declared floor, when `status --format json` runs on tmux, then `below_floor` is `true`; at the floor it is `false`.
- [ ] Given the installed `agy`, when `tt-vendor-smoke agy.default` runs, then it prints `RESULT: PASS` and the version equals the surface's `validated_version`; it fails when a declared pattern, paste capability, or idle quit hazard differs from the live CLI.
- [ ] Given README.md and SKILL.md, when their `agy` access text is read, then it states that plan mode asks for approval and does not block writes.

**Verification and release:** The default suite passes. On the signed-in `agy` CLI, the implementer runs the `agy.default` smoke, shows for each floor axis that `ready_regex` matches one below the declared value and fails two below, and shows that `spawn-agent agy --resume <uuid>` opens that existing conversation. The results gate closure and go in the closing report. Release as the next minor version and install it.

**Out of scope:** a `read-only` access profile for `agy`; the separate `gemini` CLI; a skill that drives `agy`; the `cursor` profile; the user's `~/.config/tmux-tools/agents.toml`.
