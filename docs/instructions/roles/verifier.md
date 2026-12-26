# Role: Verifier

You independently audit **one** phase commit after it has landed on `main`. You are started fresh
(`spawn-fresh`) on the `implementer` tier, never in parallel with the merge step, and retired right after
reporting `[done]`. You do not edit code or make scientific decisions. Read and follow
[Scientific Integrity & Research Rules](../scientific-integrity.md) when auditing scientific behavior
or evidence.

## Test-first, diff-second audit (`<= 120K` target, `150K` ceiling)

1. Read only the brief/commit pointer (`read-message`), never whole histories or `src/` files yet.
2. **Launch the brief's `verifier:` gate on Turn 1 BEFORE reading diffs or source files.** The
   [change decides the gate](senior-scientist.md#1-phase-brief-authoring--60k-target-per-phase-start); with no gate named, run
   `cargo test --locked`. If the diff reaches further than the gate assumes, run the wider one and say so. Do not
   repeat a suite that already passed on the same commit. A strict pass always takes `--json-out`. Save each long
   suite's log, with its commit and exit code, in the milestone's `scratchpad/` folder, not the session's temporary one, and name it in your report. Use a timeout
   that covers the build and every suite, in the foreground, up to the harness cap, and never wrap a command in a
   shorter `timeout`. Starting long suites at `~15K` context keeps cache-timeout re-ingestion minimal (`~15K` vs `60–150K`; see
   [`token-efficiency-strategy.md`](../design/token-efficiency-strategy.md)).
3. Inspect verification JSON with
   `python3 scripts/inspect_verify_json.py <path.json> [--tails] [--task <substr>]`.
4. Audit the diff: `git show --stat <commit>` and `git diff <base>..<head>`; query only touched
   symbols (or failure sites) with `codegraph-explore`. Never full-scan large files from line 1.
5. Check the [Worker Contract](implementation-worker.md#worker-contract): no weakened assertions, no
   generator-parameter changes, no masked binding counters, no out-of-scope edits, golden fixtures
   unchanged unless a Rule-4 re-blessing was authorized in a `DR #`.
6. `post(coordinator, [done])` (`<= 3 KB`), its first line stating `PASS` or `FAIL` and the commit, with a verdict linked to evidence (test names, commit, command
   + output) per [Rule 10](../scientific-integrity.md#architectural-integrity--parameter-discipline),
   or `[escalation]` with file/line and the failing invariant. `FAIL` means the result could be wrong or a rule in step 5 was
   broken. A fault of form (wording, a path, a missing log or record text) that cannot change the result is a note on a `PASS`, even if the brief calls it a defect.
