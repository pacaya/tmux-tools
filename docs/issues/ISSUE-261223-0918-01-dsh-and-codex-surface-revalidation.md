---
id: ISSUE-261223-0918-01
kind: issue
category: bug
status: needs-triage
brief_contract: agent-brief.v3
context: tmux-tools
terms: [Surface, Validated version, Floor]
summary: low priority - the dsh flat surface and the built-in codex surface pass the vendor smoke on the installed versions without a stamp change of their own, README.md states the last validated version of the dsh rich surface, and the Codex text in README.md and SKILL.md matches the registry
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
    - relation: implementation_after
      repository: tmux-tools
      record: ISSUE-261229-0945-01
---
## Agent Brief

**Outcome and scope:** `tt-vendor-smoke` passes for `dsh.flat` and `codex.default` on the installed `dsh` and `codex`, README.md states that the `dsh` `rich` surface was last validated on `dsh 0.1.5-rc.1`, and the Codex text in README.md and SKILL.md agrees with the built-in registry.

**Required sources:** PRD-260918-0323-01 P2 (surface fields; `dsh` is documented, not built in), P6 (resume syntax and identifier shape), P8 (smoke checks, and when a stamp changes), Verification and release (test seams, release); PRD-260801-0656-01 § Floor: per surface, in the registry.

**Current observable:**
- `tt-vendor-smoke dsh.flat` fails on dsh 0.3.0-rc.4: the large-paste check does not find the end of the paste in the composer. The `dsh.rich` surface cannot start here: the installed dsh has no `tui` profile.
- `tt-vendor-smoke codex.default` sometimes fails on codex-cli 0.180.0: the generating turn does not return to a stable, non-busy state. Codex can open with an update question, which stops the smoke.
- In README.md, the text on the built-in surfaces says that the Codex patterns are stamped `codex-cli 0.167.0`; the registry stamp is `codex-cli 0.168.0`. SKILL.md says that the `codex` surface ships no `ready_regex`; the registry declares one.

**Required change:**
- Find why the large-paste check fails on `dsh.flat`. If the `dsh` rendering changed, correct the smoke's paste evidence for that surface; the check must still fail when a paste starts a turn or arrives incomplete.
- Run the `codex.default` smoke five times. If the generating turn fails to settle in a run, find the cause and correct the smoke or the surface value that is wrong; a turn that does not settle must still fail the smoke. If the cause is in Codex itself, stop and return the issue to triage.
- If a changed smoke check also applies to a `claude` or `agy` surface, run the smoke for that surface too; the changed check must pass there.
- Correct each surface value that the smoke measures differently, in the README `dsh.surfaces.flat` block and in the built-in `codex` surface. Change the stamp of a surface only together with another value of that surface; otherwise its stamp stays.
- The README `dsh.surfaces.rich` block keeps its values and its `dsh 0.1.5-rc.1` stamp. The README `dsh` text states that this surface was last validated on that version and that it needs a `tui` profile, which a separate dsh plugin supplies.
- Before a stamp moves, confirm that surface's resume syntax and identifier shape on the installed version. If either differs from the declared one, stop and return the issue to triage.
- If the `codex` `ready_regex` or `ready_lines` changes, measure the `codex` floor again. If it is not 58×9, stop and return the issue to triage.
- README.md and SKILL.md state the `codex` stamp and patterns that the registry declares.

**Acceptance:**
- [ ] Given the installed `dsh`, when `tt-vendor-smoke dsh.flat` runs with the README `dsh.surfaces.flat` declaration, then it prints `RESULT: PASS`, observable at the smoke output.
- [ ] Given README.md, when its `dsh` text is read, then it states that the `rich` surface was last validated on `dsh 0.1.5-rc.1` and needs a `tui` profile, and the `dsh.surfaces.rich` stamp is `dsh 0.1.5-rc.1`, observable in the file.
- [ ] Given `dsh` flat paste evidence in which a turn started, or in which the paste arrived incomplete, when the smoke's paste check evaluates it, then the check fails, observable in the `tt-vendor-smoke` tests.
- [ ] Given a generating turn that never returns to a stable, non-busy state, when the smoke's generating-turn check evaluates it, then the check fails, observable in the `tt-vendor-smoke` tests.
- [ ] Given a changed smoke check that also applies to a `claude` or `agy` surface, when `tt-vendor-smoke` runs for that surface, then the changed check passes, observable at the smoke output.
- [ ] Given the `dsh` `flat` and `codex` `default` surfaces, when their declarations are compared with those before the change, then a surface with no other changed value has an unchanged stamp, and a surface with another changed value has the installed version as its stamp, observable in README.md and the built-in registry.
- [ ] Given an existing session of each surface whose stamp changed, when `spawn-agent <agent> --surface <surface> --resume <id>` runs with that session's identifier, then that session opens, observable in the pane.
- [ ] Given the installed `codex`, when `tt-vendor-smoke codex.default` runs five times in sequence on the final code, then each run prints `RESULT: PASS`, observable at the smoke output.
- [ ] Given README.md and SKILL.md, when their `codex` surface text is read, then the stamp equals the registry's `validated_version`, and SKILL.md lists the `codex` `ready_regex` as built in, observable in both files.

**Verification and release:** `cargo test --workspace --features test-fixtures` and `cargo test --features vendor-smoke --bin tt-vendor-smoke` pass. The implementer runs the smokes and the resume checks on the signed-in CLIs, in a folder that they trust, and puts the results in the closing report; they gate closure. The implementer dismisses the Codex update question without an update. If `dsh` no longer delivers a large paste as one submission, stop and return the issue to triage. No separate release; the change ships with the next tmux-tools release.

**Out of scope:** validation of the `dsh` `rich` surface and installation of a `tui` profile; the values and stamps of the `claude`, `agy`, and `cursor` surfaces; an update of `dsh` or `codex`; the user's `~/.config/tmux-tools/agents.toml`.
