---
id: ISSUE-261223-0918-01
kind: issue
category: bug
status: needs-triage
brief_contract: agent-brief.v3
context: tmux-tools
terms: [Surface, Validated version, Floor]
summary: low priority - both documented dsh surfaces and the built-in codex surface pass the vendor smoke on the installed versions, and the Codex text in README.md and SKILL.md matches the registry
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
      clause: p6-resume
    - relation: requires
      repository: tmux-tools
      record: PRD-260918-0323-01
      clause: p8-smoke
    - relation: requires
      repository: tmux-tools
      record: PRD-260918-0323-01
      clause: verification
    - relation: requires
      repository: tmux-tools
      record: PRD-260801-0656-01
    - relation: implementation_after
      repository: tmux-tools
      record: ISSUE-261227-2126-01
---
## Agent Brief

**Outcome and scope:** `tt-vendor-smoke` passes for `dsh.rich`, `dsh.flat`, and `codex.default` on the installed `dsh` and `codex`, their Validated version stamps name those versions, and the Codex text in README.md and SKILL.md agrees with the built-in registry.

**Required sources:** PRD-260918-0323-01 P2 (surface fields; `dsh` is documented, not built in), P6 (resume syntax and identifier shape), P8 (smoke checks and stamp), Verification and release (re-run and re-stamp when an agent's version changes); PRD-260801-0656-01 § Floor: per surface, in the registry.

**Current observable:**
- `tt-vendor-smoke dsh.flat` fails on dsh 0.3.0-rc.4: the stamp is `dsh 0.1.5-rc.1`, and the large-paste check does not find the end of the paste in the composer. The `dsh.rich` stamp names the same old version.
- The `codex.default` stamp is `codex-cli 0.168.0` and the installed version is newer. Codex can open with an update question, which stops the smoke.
- README.md says that the Codex patterns are stamped `codex-cli 0.167.0`. SKILL.md says that the `codex` surface ships no `ready_regex`; the registry declares one.

**Required change:**
- Find why the large-paste check fails on `dsh.flat`. If the `dsh` rendering changed, correct the smoke's paste evidence for that surface; the check must still fail when a paste starts a turn or arrives incomplete.
- Set each surface value that the smoke measures differently, and the stamp, in the README `dsh` blocks and in the built-in `codex` surface.
- Before a stamp moves, confirm that surface's resume syntax and identifier shape on the installed version. If either differs from the declared one, stop and return the issue to triage.
- If the `codex` `ready_regex` or `ready_lines` changes, measure the `codex` floor again. If it is not 58×9, stop and return the issue to triage.
- README.md and SKILL.md state the `codex` stamp and patterns that the registry declares.

**Acceptance:**
- [ ] Given the installed `dsh`, when `tt-vendor-smoke dsh.rich dsh.flat` runs, then it prints `RESULT: PASS` and the version equals the `validated_version` in both README blocks, observable at the smoke output.
- [ ] Given `dsh` flat paste evidence in which a turn started, or in which the end of the paste is missing, when the smoke's paste check evaluates it, then the check fails, observable in the `tt-vendor-smoke` tests.
- [ ] Given an existing session of each re-stamped surface, when `spawn-agent <agent> --surface <surface> --resume <id>` runs with that session's identifier, then that session opens, observable in the pane.
- [ ] Given the installed `codex`, when `tt-vendor-smoke codex.default` runs, then it prints `RESULT: PASS` and the version equals the built-in `validated_version`, observable at the smoke output.
- [ ] Given README.md and SKILL.md, when their `codex` surface text is read, then the stamp equals the registry's `validated_version`, and SKILL.md lists the `codex` `ready_regex` as built in, observable in both files.

**Verification and release:** `cargo test --workspace --features test-fixtures` and `cargo test --features vendor-smoke --bin tt-vendor-smoke` pass. The implementer runs the smokes and the resume checks on the signed-in CLIs, in a folder that they trust, and puts the results in the closing report; they gate closure. The implementer dismisses the Codex update question without an update. If `dsh` no longer delivers a large paste as one submission, stop and return the issue to triage. No separate release; the change ships with the next tmux-tools release.

**Out of scope:** the `claude`, `agy`, and `cursor` surfaces; an update of `dsh` or `codex`; the user's `~/.config/tmux-tools/agents.toml`.
