---
id: ISSUE-261212-0825-05
kind: issue
category: enhancement
status: ready-for-human
brief_contract: agent-brief.v3
context: tmux-tools
summary: launch and execute write OSC 7501 Status reports on every host, with app=tmux-tools exclusions for waits, delivery, and submit; release of PRD-261212-0226-01
terms: [Status report, Keep-alive wrap, Host state, Turn observation]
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
      clause: p5-status-report
    - relation: requires
      repository: tmux-tools
      record: PRD-261107-0825-01
      clause: p6-host-state
    - relation: requires
      repository: tmux-tools
      record: PRD-261212-0226-01
      clause: p6-order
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
      record: PRD-261112-2108-01
      clause: p7-other-verbs
    - relation: requires
      repository: tmux-tools
      record: PRD-261109-2223-01
      clause: p6-state
    - relation: requires
      repository: tmux-tools
      record: PRD-261107-0825-01
      clause: p9-orca
    - relation: implementation_after
      repository: tmux-tools
      record: ISSUE-261212-0825-01
    - relation: implementation_after
      repository: tmux-tools
      record: ISSUE-261212-0825-03
    - relation: implementation_after
      repository: tmux-tools
      record: ISSUE-261212-0825-04
    - relation: implementation_after
      repository: tmux-tools
      record: ISSUE-261214-2041-01
---
## Agent Brief

**Outcome and scope:** `launch` and `execute` panes report `working`, then `done` or `error`, through OSC 7501 on every host. These reports feed waits only per P5.3, and never feed delivery, submit, or Turn observation. This issue also ships the PRD-261212-0226-01 release (P6.2).

**Required sources:** PRD-261212-0226-01 P1 (Status report), P5, P6, Contracts (Status report); PRD-261112-2108-01 P6.6–P6.7 and P7.5; PRD-261109-2223-01 P6.5–P6.6; PRD-261107-0825-01 P9.9 (Orca login shell).

**Current observable:** `launch` and `execute` panes report no status, so Rex and Herdr show no progress for them.

**Required change:**
- The `launch` text and the `execute` wrapper per P5.1–P5.2, including the Orca form; `launch --bare` unchanged.
- The wait rule for Status reports per P5.3, applied to the waits of PRD-261212-0226-01 P2.3 and PRD-261107-0825-01 P6.2.
- The `app=tmux-tools` exclusions in Rex P6.6–P6.7 and Herdr P6.5–P6.6.
- Before coding the Herdr branch, resolve `[OPEN: herdr-app]`: write an OSC 7501 report with `app` in a live Herdr pane and check whether `hc get --json` returns `app`. The answer selects the Herdr `launch`/`execute` text and the conditional acceptance, and goes in the closing report. If `hc get` gives no `app`, Herdr panes write no Status report.
- README per P6.2. Version bump to the next minor.
- `CONTEXT.md` terms per PRD-261212-0226-01 P1, except Host state hold (ISSUE-261214-2041-01).

**Acceptance:**
- [ ] Given `launch --cmd 'exit 3'`, when the text sent to the host is inspected, then it writes `state=working:app=tmux-tools` before the command, runs the command as `(<cmd>); rc=$?`, and ends with `; exec $SHELL` on Rex (fake `rex` call log) and tmux (`#{pane_start_command}`); on Orca (fake `orca` call log) the end report is the last part of the text, with no `exec $SHELL`; `launch --bare` carries none, observable at the fake host call logs.
- [ ] Given `execute 'true'`, when the text sent to the host is inspected, then on tmux, Orca, and Rex it writes the `working` report before the `bash -c` command, the end report after `rc=$?`, no `exec $SHELL`, and the start and end markers unchanged, observable at the fake host call logs.
- [ ] On Herdr, the `launch` and `execute` text carries the reports or none, as the resolved `[OPEN: herdr-app]` branch decides, observable at the fake `hc` call log.
- [ ] Given the sent `launch` and `execute` text, when it runs under `/bin/sh`, then `exit 3` writes `state=error:app=tmux-tools` with `msg` = base64 of `exit 3`, and `true` writes `state=done:app=tmux-tools` with `msg` = base64 of `exit 0`, observable in the bytes the text writes.
- [ ] Given a Rex `launch` block whose command still runs with a quiet screen and whose `working` report is older than the wait, when `wait-idle` runs, then it keeps waiting until the command ends, observable at `wait-idle --format json`.
- [ ] Given a Rex block whose `done` report is older than the wait, when `send` types a command and `wait-idle` runs, then the old `done` does not end the wait and screen rules decide, observable at `wait-idle --format json` (`completion_source` not `host_state`).
- [ ] Given a Rex pane whose only status after the send is a wrapper `done`, when `prompt --format json` runs, then `submit` is `accepted` and Turn observation is false, observable at `prompt --format json`.
- [ ] Only when `[OPEN: herdr-app]` resolves to "`hc get` gives `app`": given a Herdr pane whose only status is a wrapper report, when `prompt` runs, then delivery is not guaranteed (a multi-line prompt is refused before transmission), and a wrapper `working` written after the send gives `submit: accepted` and no Turn observation, observable at `prompt --format json` and stderr.
- [ ] Given `execute`, when the command ends, then its exit code and completion are unchanged, observable at the existing `execute` contract cases.

**Verification and release:**
- Default suite passes.
- `TMUX_TOOLS_LIVE_REX=1`: a `launch` block shows `working`, then `done` in `program_status`.
- Live checks before release, run by the implementer, with results recorded in README and the closing report:
  - Herdr shows `working`, then `done` when `hc get` gives `app`, and the launch text carries no Status report otherwise.
  - Orca: status shown, or ignored with no visible text.
  - tmux: `capture` of a `launch` pane shows no sequence text.
- Release the minor version after ISSUE-261212-0825-01, -03, -04, and ISSUE-261214-2041-01 land. Rolling back the release also reverts the ISSUE-261212-0825-02 skill commit.

**Out of scope:** `rex run --keep-open`; skill changes.

## Context Pack — canonical at claim (2026-12-14T21:59:27Z)

**Contract approval:** `claim-20261214T215927Z` · canonical · revision check complete

**Issue binding:** `tmux-tools:ISSUE-261212-0825-05` · revision `522a93a09e19dd238393580757a5e1dd288d9637` · sha256 `89ca2f9baf77f3f47c0043b416087066b59f83f7207f210235200dbfce6d0b2d`

**Required source objects:**
- `tmux-tools:PRD-261107-0825-01#p6-host-state` · revision `586746fc0892c35e20fec72f9e7b22a455e40f68` · sha256 `de773a5fb98dbd9ec84e6659396054148c05595eb6c27ab1ec47d25faad28837` · `objects/de773a5fb98dbd9ec84e6659396054148c05595eb6c27ab1ec47d25faad28837.md`
- `tmux-tools:PRD-261107-0825-01#p9-orca` · revision `586746fc0892c35e20fec72f9e7b22a455e40f68` · sha256 `e85d135b0b41accb5b23af3e89b1056d83639ef8690d2c8cb6a1359eaecfb635` · `objects/e85d135b0b41accb5b23af3e89b1056d83639ef8690d2c8cb6a1359eaecfb635.md`
- `tmux-tools:PRD-261109-2223-01#p6-state` · revision `586746fc0892c35e20fec72f9e7b22a455e40f68` · sha256 `a2667f8a1bad87842281e926e741ea8d36538a8cf5d095a90791adb6a7b5200d` · `objects/a2667f8a1bad87842281e926e741ea8d36538a8cf5d095a90791adb6a7b5200d.md`
- `tmux-tools:PRD-261112-2108-01#p6-state` · revision `586746fc0892c35e20fec72f9e7b22a455e40f68` · sha256 `7c29da11919d926011df122e26a60cbc8e0c5135c2d4a1d649114b95e147ebf9` · `objects/7c29da11919d926011df122e26a60cbc8e0c5135c2d4a1d649114b95e147ebf9.md`
- `tmux-tools:PRD-261112-2108-01#p7-other-verbs` · revision `586746fc0892c35e20fec72f9e7b22a455e40f68` · sha256 `21db28486cf4c2be88534fdc34f41395d01caa008bcf4b706c84e640c0481031` · `objects/21db28486cf4c2be88534fdc34f41395d01caa008bcf4b706c84e640c0481031.md`
- `tmux-tools:PRD-261212-0226-01#contracts` · revision `586746fc0892c35e20fec72f9e7b22a455e40f68` · sha256 `3408e799986d5c915c853871ed30d70d4e0268129556c710cf5095871b878104` · `objects/3408e799986d5c915c853871ed30d70d4e0268129556c710cf5095871b878104.md`
- `tmux-tools:PRD-261212-0226-01#p1-definitions` · revision `586746fc0892c35e20fec72f9e7b22a455e40f68` · sha256 `99af1a6163df7440968dc1348aa5ccd82b16e1c5397692f6305eb98f47f2f11b` · `objects/99af1a6163df7440968dc1348aa5ccd82b16e1c5397692f6305eb98f47f2f11b.md`
- `tmux-tools:PRD-261212-0226-01#p2-done` · revision `586746fc0892c35e20fec72f9e7b22a455e40f68` · sha256 `8f256f45f68c47bc31f54421a2e8fd08b9921a8b3f2bcb8b740a8f24cd6442da` · `objects/8f256f45f68c47bc31f54421a2e8fd08b9921a8b3f2bcb8b740a8f24cd6442da.md`
- `tmux-tools:PRD-261212-0226-01#p5-status-report` · revision `586746fc0892c35e20fec72f9e7b22a455e40f68` · sha256 `857fc5ff96c7485e4f491b351749fdbb7911830f9f068797ba5061aecfbba9a4` · `objects/857fc5ff96c7485e4f491b351749fdbb7911830f9f068797ba5061aecfbba9a4.md`
- `tmux-tools:PRD-261212-0226-01#p6-order` · revision `586746fc0892c35e20fec72f9e7b22a455e40f68` · sha256 `1ce8ca00d83855727f0b011beb4ba13a6fc5a0f0ab223d155db7f008b221d3f8` · `objects/1ce8ca00d83855727f0b011beb4ba13a6fc5a0f0ab223d155db7f008b221d3f8.md`

**Bundle manifest:** `.planning-contracts/bundles/ISSUE-261212-0825-05/manifest.json`

**Test seam:** fake host call logs (`tests/contract/fake_rex.py`, the fake Orca CLI, `tests/contract/fake_hc.py`, tmux `#{pane_start_command}`); `wait-idle --format json`; `prompt --format json`; existing `execute` contract cases

## Code Review

Review: `issue-261212-0825-05-code-review-20261214-230114.md` — Outcome: EXHAUSTED (stopped on PREMISE_CHANGED H1; no correction batch ran)

## Repair Notes

- kind: decision
- Attempt: claimed_by `implement-issue@agentmac`, claimed_at `2026-12-14T21:59:27Z`; ROUTE: claude — deepseek-suspended; TDD: red-green at the fake host call logs, `wait-idle --format json`, `prompt --format json`.
- Environment context: /tmp/claude-cli-env-rex-follow-ups.md sha256=ef2b744601ecc407242f2d01ba89d3293a0c20ea53021fee0b87a46b6d6cb107
- WIP: branch `wip/ISSUE-261212-0825-05-20261214T230114Z`, commit `4ccb519406988b008807d538f3174d76a914fea9` (implementation, tests, CONTEXT.md, README, 0.12.0 bump; not installed).
- `[OPEN: herdr-app]` resolved live: `hc get --json` gives `status.app`.
- Maintainer choice (review finding H1): Herdr clears a wrapper `done`/`error` to `null` about 150 ms after the end report, so it never passes the Host state hold, and P2.3 "a later `null` keeps the wait" makes a `--for turn` wait on a Herdr `launch` pane end only at timeout. Competing outcomes: (a) Herdr `launch`/`execute` write no Status report; (b) a Status report `working` does not count as "Host state seen" for the P2.3 later-`null` rule, so the screen or `--fallback-until` decides after the clear; (c) keep the current behaviour and document the timeout. The chosen rule updates PRD-261212-0226-01 P5.3/P2.3 and the approval before resume.
- Resume phase: after the decision and reapproval, restore the WIP commit, implement the chosen rule with a Herdr `working → done → null` regression at `wait-idle --format json`, fix review finding L1, then re-run the targeted review recheck, full suite, and release install.
- Correction count: 0; no-progress count: 0.
