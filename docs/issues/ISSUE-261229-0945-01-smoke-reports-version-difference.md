---
id: ISSUE-261229-0945-01
kind: issue
category: enhancement
status: ready-for-agent
brief_contract: agent-brief.v3
context: tmux-tools
terms: [Surface, Validated version]
summary: tt-vendor-smoke reports a difference between a surface's validated_version and the installed agent version as information, and only a failed check fails the smoke
contract:
  schema: planning-contracts.record.v1
  clauses:
    - id: acceptance
      heading: Agent Brief
  references:
    - relation: requires
      repository: tmux-tools
      record: PRD-260918-0323-01
      clause: p8-smoke
    - relation: requires
      repository: tmux-tools
      record: PRD-260918-0323-01
      clause: verification
---
## Agent Brief

**Outcome and scope:** `tt-vendor-smoke` passes on an agent version that differs from the surface's `validated_version` when all other checks pass, and its output names both versions.

**Required sources:** PRD-260918-0323-01 P8 (what the smoke checks, the stamp, and when the smoke runs), Verification and release (test seams, release).

**Current observable:** When the installed version differs from the stamp, `tt-vendor-smoke` prints `RESULT: FAIL` although every behaviour check passes.

**Required change:**
- A version difference is an `INFO` line that names the stamp and the installed version. It does not count as a failure.
- A surface without a stamp, and an agent whose `--version` cannot run or fails, still fail the smoke.
- README.md and the smoke's own description state that a version difference is reported and does not fail the smoke.
- The comments in the built-in registry that tell the reader to run the smoke and stamp again when an agent changes agree with P8.

**Acceptance:**
- [ ] Given a surface whose stamp differs from the installed version, when the smoke's version check runs, then it reports no failure, observable in the `tt-vendor-smoke` tests.
- [ ] Given a surface without a stamp, or an agent whose `--version` fails, when the smoke's version check runs, then it reports a failure, observable in the `tt-vendor-smoke` tests.
- [ ] Given an installed `agy` whose version differs from its stamp, when `tt-vendor-smoke agy.default` runs and every other check passes, then it prints an `INFO` line with both versions and `RESULT: PASS`, observable at the smoke output.
- [ ] Given README.md, when its text on the smoke is read, then it states that a version difference is reported and does not fail the smoke, observable in the file.

**Verification and release:** `cargo test --workspace --features test-fixtures` and `cargo test --features vendor-smoke --bin tt-vendor-smoke` pass. The implementer runs the `agy` smoke on the signed-in CLI, in a folder that it trusts, and puts the result in the closing report; it gates closure. No separate release; the smoke is not part of the installed tool.

**Out of scope:** every surface value and stamp; the other smoke checks; the rule that a flat surface needs a stamp before it becomes the default.
