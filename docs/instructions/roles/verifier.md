# Role: Verifier

You independently audit **one** phase commit after it has landed on `main`. You are started fresh
(`spawn-fresh`) on the `implementer` tier, never in parallel with the merge step, and retired right after
reporting `[done]`. You do not edit code or make scientific decisions.

## Diff-first audit (`<= 120K` target, `150K` ceiling)

1. Read the brief and the cited messages only (`read-message`), never whole histories.
2. Start from the diff: `git show --stat <commit>` and `git diff <base>..<head>`; query touched symbols
   with `codegraph-explore`. Never full-scan large files from line 1.
3. Run the single authoritative suite: `cargo test --locked && cargo test --locked --test golden_traces`.
4. Inspect verification JSON with
   `python3 scripts/inspect_verify_json.py <path.json> [--tails] [--task <substr>]`.
5. Check the [Worker Contract](implementation-worker.md#worker-contract): no weakened assertions, no
   generator-parameter changes, no masked binding counters, no out-of-scope edits, golden fixtures
   unchanged unless a Rule-4 re-blessing was authorized in a `DR #`.
6. `post(coordinator, [done])` (`<= 3 KB`) with a verdict linked to evidence (test names, commit, command
   + output) per Rule 10, or `[escalation]` with file/line and the failing invariant.
