---
id: ISSUE-261212-0825-04
kind: issue
category: enhancement
status: ready-for-agent
brief_contract: agent-brief.v3
context: tmux-tools
summary: status and kill JSON report resume_command from Rex program_resume_records, read by kill before it closes the block
terms: [Resume command]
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
      clause: p4-resume
    - relation: requires
      repository: tmux-tools
      record: PRD-261212-0226-01
      clause: contracts
    - relation: implementation_after
      repository: tmux-tools
      record: ISSUE-261212-0825-03
---
## Agent Brief

**Outcome and scope:** `status --format json` and `kill --format json` report `resume_command` per PRD-261212-0226-01 P4. Owns P4 only.

**Required sources:** PRD-261212-0226-01 P1 (Resume command), P4, Contracts (JSON results, Rex calls used).

**Current observable:** Neither result has a `resume_command` key; callers read the resume handle from the screen.

**Required change:**
- On Rex, read `rex block call -s <block> -b <block> program_resume_records`. Report the `command` array of the `chosen: true` record, trusted or not; `null` otherwise or on a failed read.
- `kill` reads it before it closes the block, and a failed read never stops the kill or fails `status`.
- tmux, Orca, and Herdr report `null`. Concise output is unchanged.

**Acceptance:**
- [ ] Given a Rex block whose chosen record has `untrusted_reason: wrapped` and `command: ["claude","--resume","<uuid>"]`, when `status --format json` and then `kill --format json` run, then both report that array, observable at the CLI.
- [ ] Given a failing `program_resume_records` call, when `kill --format json` runs, then the block is closed, the record deleted, and the result carries the key `resume_command` with value `null`; `status --format json` also carries the key with value `null` and exits 0, observable at the CLI and `list`.
- [ ] Given no chosen record, or a tmux, Orca, or Herdr pane, when `status --format json` runs, then the result carries the key `resume_command` with value `null`, observable at the CLI.

**Verification and release:** Default suite passes. The implementer runs `TMUX_TOOLS_LIVE_REX=1`, which kills a Claude pane whose `resume_command` holds `--resume <uuid>`; it gates closure and its result goes in the closing report. Released by ISSUE-261212-0825-05.

**Out of scope:** changing skills to consume `resume_command`; resume rules in the Rex config.
