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

## Horizon radar (open milestones)

- **M6 & §10 — Interventional action (`H10`) & closing the meta-level:** keep interventional queries on
  `BoundaryOut` separated from passive observational baselines, and keep meta-rules minimal and
  parameter-free for eventual substrate representation.
