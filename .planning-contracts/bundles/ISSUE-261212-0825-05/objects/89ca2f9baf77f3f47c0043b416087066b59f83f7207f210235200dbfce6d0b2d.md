---
id: ISSUE-261212-0825-05
kind: issue
category: enhancement
status: ready-for-agent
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
