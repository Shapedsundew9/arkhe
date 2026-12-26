# Milestone Invariants & Horizon Radar

Durable lessons the Chief Scientist and coordinator must preserve when ruling on later milestones, and the
known risks of open milestones. Status and attainment evidence live in
[Charter §7](foundational_research_charter_v3.md#7-milestones) and [research_record.md](research_record.md);
retained regression suites live in [`retained_baselines.json`](retained_baselines.json). At each `S4`
closeout the Chief Scientist moves the closed milestone from the horizon to the retained list.

## Retained invariants (closed milestones)

Retained suites preserve capabilities: their gates must pass on the current integrated learner, not
reproduce historical trajectories. Bit-identical golden traces apply only to changes intended to
preserve behaviour; intentional design changes may update them with a written derivation.

- **M3 — Free-rider resistance & compression (`H4`):** guard the boundary between parasitic no-op detours
  and shared multi-output `Split` subgraphs; preserve `TicksPerHop` phase parity, active comparator cones,
  and exact state-register mapping.
- **M4a — Scheduled wake–sleep cycles (`S-A` vs. `S-B`, `H5`–`H6`, `DR #50`):** preserve strict
  equal-compute `TickBudget` and node-eval parity (`max_node_eval_ratio <= 1.0`), grounded-loop
  suspension, S-B fact-buffer adjudication, and epistemic MDL conservation across sleep boundaries.
- **M4b — Theorem discovery & consolidation (`H7` and scoped `Clean H5`, `DR #57`):** preserve all four
  Charter §4.3 promotion gates (unrefuted, matches facts, lowers total `L_epistemic` after paying
  $L(\text{palette})$, formally verified bit-vector / e-graph equivalence), strict `1:1` metered raw
  parity (`Option 1`), and causal online `G4B.1` containment (`raw_C <= max(raw_A, raw_B)`).
- **M4c — Cross-task axiom transfer & Level-2 composition (`T4` / `H8`, `DR #63`):** preserve the
  persistent verified `AxiomLibrary` across wake sprouting, Markov-blanket + port-canonicalized interface
  filtering, `1:1` expanded Level-0 eval parity (`Option 1`) on atomic wake macro-sprouting, acyclic
  Level-2 hierarchical MDL composition (`reuse_depth >= 2`), and usage-based palette retirement.
- **M5 — Variable & heterogeneous width scaling ($k \in \{1, 2, 4, 8\}$, `TRUNC`/`EXT`, `H9`, `DR #66`–`#68`):**
  preserve the width-consistent prequential KT diagnostic law ($\Delta L_{\text{preq}} > 0$, $W_{\text{diag}}(k)$
  scaling, 2-adic Newton-Hensel affine channel for $k \ge 3$), exact algebraic sensitivity for $k > 4$,
  ring-fragment `TRUNC` theorem lifting strictly over `{ADD, SUB, MUL, DELAY, SPLIT}` (unconditionally
  rejecting `EQZ`/`EXT`, `init & dst.mask()`), strict heterogeneous port/edge width typing, and comparable
  external-MDL accounting charging width tags and `TRUNC`/`EXT` conversions explicitly.
- **M6a — Interventional falsification on `C1`–`C3` (`H10` in part, `DR #69`–`#73`; `S4` approved, in effect once a verifier confirms R1-R6):**
  preserve the reward mask on self-intervened ports, unscored action ports, observation before action, pre-action identity with the
  passive twin, equal compute, the derived lock and refutation laws, and exclusion of refuted laws from every committed edit. The `m6` suite
  gates `G6.1`, `G6.2a`, `G6.3a`, `G6.3b` and `G6.4`; `G6.2b` is reported only. The lock guards can withhold locks and cost power.
  No claim on active queries or on `H10` under noise; the limits in `DR #72` go with every result.

## Horizon radar (open milestones)

- **M6b — Active queries (`H10` on `C4`, `G6.5`):** open and not started; needs its own plan and fresh banks (71.11). It follows M7a and
  precedes M7b, and needs an `S4` or a recorded kill before M8 is pre-registered (`DR #73`).
- **M6b & §10 — Interventional action (`H10`) & closing the meta-level:** keep interventional queries on
  `BoundaryOut` separated from passive observational baselines, and keep meta-rules minimal and
  parameter-free for eventual substrate representation.
