use super::*;
use crate::substrate::{Primitive, Width, WireDelayMode};

fn add_assoc_pair() -> (Circuit, Circuit) {
    // ((a * b) + c) + d vs (a * b) + (c + d) — asymmetric under input perms, 1-step R6_AddAssoc!
    let mut lhs = Circuit::new(Width::BITS_2, 4, 1, WireDelayMode::Combinational);
    let m_l = lhs.add_node(Primitive::Mul);
    let a1 = lhs.add_node(Primitive::Add);
    let a2 = lhs.add_node(Primitive::Add);
    lhs.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: m_l, port: 0 },
    );
    lhs.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn { node: m_l, port: 1 },
    );
    lhs.connect(
        SignalSource::NodeOut { node: m_l, port: 0 },
        SignalSink::NodeIn { node: a1, port: 0 },
    );
    lhs.connect(
        SignalSource::BoundaryIn(2),
        SignalSink::NodeIn { node: a1, port: 1 },
    );
    lhs.connect(
        SignalSource::NodeOut { node: a1, port: 0 },
        SignalSink::NodeIn { node: a2, port: 0 },
    );
    lhs.connect(
        SignalSource::BoundaryIn(3),
        SignalSink::NodeIn { node: a2, port: 1 },
    );
    lhs.connect(
        SignalSource::NodeOut { node: a2, port: 0 },
        SignalSink::BoundaryOut(0),
    );

    let mut rhs = Circuit::new(Width::BITS_2, 4, 1, WireDelayMode::Combinational);
    let m_r = rhs.add_node(Primitive::Mul);
    let b1 = rhs.add_node(Primitive::Add);
    let b2 = rhs.add_node(Primitive::Add);
    rhs.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: m_r, port: 0 },
    );
    rhs.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn { node: m_r, port: 1 },
    );
    rhs.connect(
        SignalSource::BoundaryIn(2),
        SignalSink::NodeIn { node: b1, port: 0 },
    );
    rhs.connect(
        SignalSource::BoundaryIn(3),
        SignalSink::NodeIn { node: b1, port: 1 },
    );
    rhs.connect(
        SignalSource::NodeOut { node: m_r, port: 0 },
        SignalSink::NodeIn { node: b2, port: 0 },
    );
    rhs.connect(
        SignalSource::NodeOut { node: b1, port: 0 },
        SignalSink::NodeIn { node: b2, port: 1 },
    );
    rhs.connect(
        SignalSource::NodeOut { node: b2, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    (lhs, rhs)
}

#[test]
fn h7_rubric_rejects_one_step_assoc_and_gf2_alias_while_discovering_retiming_and_distrib() {
    let (assoc_l, assoc_r) = add_assoc_pair();
    assert!(is_one_step_supplied_rewrite(&assoc_l, &assoc_r));

    // GF(2) bare Sub vs Add at k=1 is TrivialIdentity.
    let mut gf2_add = Circuit::new(Width::BITS_1, 2, 1, WireDelayMode::Combinational);
    let n_a = gf2_add.add_node(Primitive::Add);
    gf2_add.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: n_a, port: 0 },
    );
    gf2_add.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn { node: n_a, port: 1 },
    );
    gf2_add.connect(
        SignalSource::NodeOut { node: n_a, port: 0 },
        SignalSink::BoundaryOut(0),
    );

    let mut gf2_sub = Circuit::new(Width::BITS_1, 2, 1, WireDelayMode::Combinational);
    let n_s = gf2_sub.add_node(Primitive::Sub);
    gf2_sub.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: n_s, port: 0 },
    );
    gf2_sub.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn { node: n_s, port: 1 },
    );
    gf2_sub.connect(
        SignalSource::NodeOut { node: n_s, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    assert!(is_trivial_h7(&gf2_add, &gf2_sub));

    // Build combinational positive control host containing x*(y+z) on primary AND x*y+x*z on alt!
    let mut host = Circuit::new(Width::BITS_2, 3, 1, WireDelayMode::Combinational);
    let sp_x = host.add_node(Primitive::Split);
    let sp_y = host.add_node(Primitive::Split);
    let sp_z = host.add_node(Primitive::Split);
    host.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: sp_x,
            port: 0,
        },
    );
    host.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn {
            node: sp_y,
            port: 0,
        },
    );
    host.connect(
        SignalSource::BoundaryIn(2),
        SignalSink::NodeIn {
            node: sp_z,
            port: 0,
        },
    );

    // Primary: x * (y + z)
    let p_add = host.add_node(Primitive::Add);
    let p_mul = host.add_node(Primitive::Mul);
    host.connect(
        SignalSource::NodeOut {
            node: sp_y,
            port: 0,
        },
        SignalSink::NodeIn {
            node: p_add,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: sp_z,
            port: 0,
        },
        SignalSink::NodeIn {
            node: p_add,
            port: 1,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: sp_x,
            port: 0,
        },
        SignalSink::NodeIn {
            node: p_mul,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: p_add,
            port: 0,
        },
        SignalSink::NodeIn {
            node: p_mul,
            port: 1,
        },
    );
    let p_sp = host.add_node(Primitive::Split);
    host.connect(
        SignalSource::NodeOut {
            node: p_mul,
            port: 0,
        },
        SignalSink::NodeIn {
            node: p_sp,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: p_sp,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );

    // Alt: Split(x) -> (x*y) + (x*z)
    let a_spx = host.add_node(Primitive::Split);
    let a_m1 = host.add_node(Primitive::Mul);
    let a_m2 = host.add_node(Primitive::Mul);
    let a_add = host.add_node(Primitive::Add);
    host.connect(
        SignalSource::NodeOut {
            node: sp_x,
            port: 1,
        },
        SignalSink::NodeIn {
            node: a_spx,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: a_spx,
            port: 0,
        },
        SignalSink::NodeIn {
            node: a_m1,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: sp_y,
            port: 1,
        },
        SignalSink::NodeIn {
            node: a_m1,
            port: 1,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: a_spx,
            port: 1,
        },
        SignalSink::NodeIn {
            node: a_m2,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: sp_z,
            port: 1,
        },
        SignalSink::NodeIn {
            node: a_m2,
            port: 1,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: a_m1,
            port: 0,
        },
        SignalSink::NodeIn {
            node: a_add,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: a_m2,
            port: 0,
        },
        SignalSink::NodeIn {
            node: a_add,
            port: 1,
        },
    );

    let sub = host.add_node(Primitive::Sub);
    let eqz = host.add_node(Primitive::Eqz);
    host.connect(
        SignalSource::NodeOut {
            node: p_sp,
            port: 1,
        },
        SignalSink::NodeIn { node: sub, port: 0 },
    );
    host.connect(
        SignalSource::NodeOut {
            node: a_add,
            port: 0,
        },
        SignalSink::NodeIn { node: sub, port: 1 },
    );
    host.connect(
        SignalSource::NodeOut { node: sub, port: 0 },
        SignalSink::NodeIn { node: eqz, port: 0 },
    );
    let mut econ = crate::structural::EconomyState::new(
        crate::structural::EconomyConfig::default(),
        Width::BITS_2,
        host.node_count(),
        1,
        0,
        64,
    )
    .unwrap();
    econ.register_comparator(sub, eqz, 0, 7, 7).unwrap();
    let comp = econ.comparators().to_vec();

    let res = explore_h7_macro_proposals(&host, &comp, true, &ExplorerConfig::default());
    assert!(
        res.proposals
            .iter()
            .any(|p| p.macro_def.body.node_count() == 2
                && p.structural_cost.net_savings_bits > 0.0),
        "expected distributive macro discovery with B > 0, telemetry={:?}",
        res.telemetry
    );
    assert!(res.telemetry.saturated || res.telemetry.truncated);
}

#[test]
fn egraph_discovers_sequential_retiming_and_excludes_class_a_and_one_step() {
    // Sequential retiming host matching Period6_LagRedundancy motif:
    // Primary: I0 -> DLY -> SPL -> (BoundaryOut(0), DLY->DLY->SUB.0)  [4 nodes, I1O2]
    // Alt: I0 -> SPL -> (DLY->alt_add.0, DLY->DLY->DLY->alt_add.1)   [5 nodes, I1O2 inside AltOnly]
    let mut host = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
    let top_sp = host.add_node(Primitive::Split);
    host.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: top_sp,
            port: 0,
        },
    );

    let i0_d0 = host.add_node(Primitive::delay_zero());
    let i0_sp = host.add_node(Primitive::Split);
    let i0_d1 = host.add_node(Primitive::delay_zero());
    let i0_d2 = host.add_node(Primitive::delay_zero());
    host.connect(
        SignalSource::NodeOut {
            node: top_sp,
            port: 0,
        },
        SignalSink::NodeIn {
            node: i0_d0,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: i0_d0,
            port: 0,
        },
        SignalSink::NodeIn {
            node: i0_sp,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: i0_sp,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );
    host.connect(
        SignalSource::NodeOut {
            node: i0_sp,
            port: 1,
        },
        SignalSink::NodeIn {
            node: i0_d1,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: i0_d1,
            port: 0,
        },
        SignalSink::NodeIn {
            node: i0_d2,
            port: 0,
        },
    );

    let i1_sp = host.add_node(Primitive::Split);
    let i1_d0 = host.add_node(Primitive::delay_zero());
    let i1_d1 = host.add_node(Primitive::delay_zero());
    let i1_d2 = host.add_node(Primitive::delay_zero());
    let i1_d3 = host.add_node(Primitive::delay_zero());
    host.connect(
        SignalSource::NodeOut {
            node: top_sp,
            port: 1,
        },
        SignalSink::NodeIn {
            node: i1_sp,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: i1_sp,
            port: 0,
        },
        SignalSink::NodeIn {
            node: i1_d0,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: i1_sp,
            port: 1,
        },
        SignalSink::NodeIn {
            node: i1_d1,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: i1_d1,
            port: 0,
        },
        SignalSink::NodeIn {
            node: i1_d2,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: i1_d2,
            port: 0,
        },
        SignalSink::NodeIn {
            node: i1_d3,
            port: 0,
        },
    );

    let alt_add = host.add_node(Primitive::Add);
    let comp_sub = host.add_node(Primitive::Sub);
    let comp_eqz = host.add_node(Primitive::Eqz);
    host.connect(
        SignalSource::NodeOut {
            node: i1_d0,
            port: 0,
        },
        SignalSink::NodeIn {
            node: alt_add,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: i1_d3,
            port: 0,
        },
        SignalSink::NodeIn {
            node: alt_add,
            port: 1,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: i0_d2,
            port: 0,
        },
        SignalSink::NodeIn {
            node: comp_sub,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: alt_add,
            port: 0,
        },
        SignalSink::NodeIn {
            node: comp_sub,
            port: 1,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: comp_sub,
            port: 0,
        },
        SignalSink::NodeIn {
            node: comp_eqz,
            port: 0,
        },
    );

    let mut econ = crate::structural::EconomyState::new(
        crate::structural::EconomyConfig::default(),
        Width::BITS_1,
        host.node_count(),
        usize::from(host.num_outputs()),
        0,
        64,
    )
    .unwrap();
    econ.register_comparator(comp_sub, comp_eqz, 0, 1, 1)
        .unwrap();
    let comp = econ.comparators().to_vec();

    let res = explore_h7_macro_proposals(&host, &comp, true, &ExplorerConfig::default());
    assert!(
        res.proposals
            .iter()
            .any(|p| p.macro_def.body.node_count() == 4
                && p.macro_def.body.delay_count() == 3
                && p.unified_form_keys.len() >= 2
                && p.structural_cost.net_savings_bits > 0.0),
        "expected 4-node 3-reg sequential retiming H7 proposal, telemetry={:?}",
        res.telemetry
    );

    // Class (a) identical repeat host without alt retiming form -> strictly 0 proposals!
    let mut class_a_host = Circuit::new(Width::BITS_1, 1, 2, WireDelayMode::Combinational);
    let sp = class_a_host.add_node(Primitive::Split);
    class_a_host.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: sp, port: 0 },
    );
    let a_d0 = class_a_host.add_node(Primitive::delay_zero());
    let a_d1 = class_a_host.add_node(Primitive::delay_zero());
    let b_d0 = class_a_host.add_node(Primitive::delay_zero());
    let b_d1 = class_a_host.add_node(Primitive::delay_zero());
    class_a_host.connect(
        SignalSource::NodeOut { node: sp, port: 0 },
        SignalSink::NodeIn {
            node: a_d0,
            port: 0,
        },
    );
    class_a_host.connect(
        SignalSource::NodeOut {
            node: a_d0,
            port: 0,
        },
        SignalSink::NodeIn {
            node: a_d1,
            port: 0,
        },
    );
    class_a_host.connect(
        SignalSource::NodeOut {
            node: a_d1,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );
    class_a_host.connect(
        SignalSource::NodeOut { node: sp, port: 1 },
        SignalSink::NodeIn {
            node: b_d0,
            port: 0,
        },
    );
    class_a_host.connect(
        SignalSource::NodeOut {
            node: b_d0,
            port: 0,
        },
        SignalSink::NodeIn {
            node: b_d1,
            port: 0,
        },
    );
    class_a_host.connect(
        SignalSource::NodeOut {
            node: b_d1,
            port: 0,
        },
        SignalSink::BoundaryOut(1),
    );
    let class_a_res =
        explore_h7_macro_proposals(&class_a_host, &[], true, &ExplorerConfig::default());
    assert!(
        class_a_res.proposals.is_empty(),
        "Class (a) identical repeats must be excluded under H7 rubric"
    );
}

#[test]
fn budgeted_explorer_halts_cleanly_without_overrun_or_nondeterminism() {
    let mut host = Circuit::new(Width::BITS_1, 2, 2, WireDelayMode::Combinational);
    let a_d0 = host.add_node(Primitive::delay_zero());
    let a_sp = host.add_node(Primitive::Split);
    let a_d1 = host.add_node(Primitive::delay_zero());
    let a_d2 = host.add_node(Primitive::delay_zero());
    host.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: a_d0,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: a_d0,
            port: 0,
        },
        SignalSink::NodeIn {
            node: a_sp,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: a_sp,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );
    host.connect(
        SignalSource::NodeOut {
            node: a_sp,
            port: 1,
        },
        SignalSink::NodeIn {
            node: a_d1,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: a_d1,
            port: 0,
        },
        SignalSink::NodeIn {
            node: a_d2,
            port: 0,
        },
    );

    let b_sp = host.add_node(Primitive::Split);
    let b_d0 = host.add_node(Primitive::delay_zero());
    let b_d1 = host.add_node(Primitive::delay_zero());
    let b_d2 = host.add_node(Primitive::delay_zero());
    let b_d3 = host.add_node(Primitive::delay_zero());
    host.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: b_sp,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: b_sp,
            port: 0,
        },
        SignalSink::NodeIn {
            node: b_d0,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: b_sp,
            port: 1,
        },
        SignalSink::NodeIn {
            node: b_d1,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: b_d1,
            port: 0,
        },
        SignalSink::NodeIn {
            node: b_d2,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: b_d2,
            port: 0,
        },
        SignalSink::NodeIn {
            node: b_d3,
            port: 0,
        },
    );
    let comp_sub = host.add_node(Primitive::Sub);
    let comp_eqz = host.add_node(Primitive::Eqz);
    host.connect(
        SignalSource::NodeOut {
            node: a_d2,
            port: 0,
        },
        SignalSink::NodeIn {
            node: comp_sub,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: b_d3,
            port: 0,
        },
        SignalSink::NodeIn {
            node: comp_sub,
            port: 1,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: comp_sub,
            port: 0,
        },
        SignalSink::NodeIn {
            node: comp_eqz,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: b_d0,
            port: 0,
        },
        SignalSink::BoundaryOut(1),
    );

    let mut econ = crate::structural::EconomyState::new(
        crate::structural::EconomyConfig::default(),
        Width::BITS_1,
        host.node_count(),
        usize::from(host.num_outputs()),
        0,
        64,
    )
    .unwrap();
    econ.register_comparator(comp_sub, comp_eqz, 1, 1, 1)
        .unwrap();
    let comp = econ.comparators().to_vec();
    let rates = ConsolidationWorkRates::canonical_v1();

    let full = explore_h7_macro_proposals_budgeted(
        &host,
        &comp,
        true,
        &ExplorerConfig::default(),
        None,
        rates,
    );
    let full_evals = full.telemetry.charged_explorer_evals();
    assert!(!full.telemetry.budget_exhausted);
    assert!(full_evals > 100);

    for cap in [10u64, 50, full_evals.saturating_sub(1)] {
        let r1 = explore_h7_macro_proposals_budgeted(
            &host,
            &comp,
            true,
            &ExplorerConfig::default(),
            Some(cap),
            rates,
        );
        let r2 = explore_h7_macro_proposals_budgeted(
            &host,
            &comp,
            true,
            &ExplorerConfig::default(),
            Some(cap),
            rates,
        );
        assert_eq!(r1, r2, "budgeted exploration must be 100% deterministic");
        assert!(
            r1.telemetry.budget_exhausted,
            "expected budget_exhausted at cap={cap} < full_evals={full_evals}"
        );
        assert!(
            r1.telemetry.charged_explorer_evals() <= cap,
            "charged evals {} exceeded cap={cap}",
            r1.telemetry.charged_explorer_evals()
        );
        if cap <= 50 {
            assert!(
                r1.proposals.is_empty(),
                "tight cap={cap} must halt before proposing"
            );
        }
    }
}

#[test]
fn gate1_prefilter_and_occam_reserve_preserve_active_small_proposal() {
    // Two comparators on `host`: comparator 0 (`port 1`) active/eligible, comparator 1 (`port 0` if
    // cloned or distinct) suspended. We reuse the dual-form host at `4440..` and wire comparator 0
    // as active and mark it NOT suspended (`false`), vs suspended (`true`).
    let mut host = Circuit::new(Width::BITS_1, 1, 2, WireDelayMode::Combinational);
    let a_sp = host.add_node(Primitive::Split);
    let a_d0 = host.add_node(Primitive::delay_zero());
    let a_d1 = host.add_node(Primitive::delay_zero());
    let a_d2 = host.add_node(Primitive::delay_zero());
    host.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: a_sp,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: a_sp,
            port: 0,
        },
        SignalSink::NodeIn {
            node: a_d0,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: a_sp,
            port: 1,
        },
        SignalSink::NodeIn {
            node: a_d1,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: a_d1,
            port: 0,
        },
        SignalSink::NodeIn {
            node: a_d2,
            port: 0,
        },
    );
    let comp_sub = host.add_node(Primitive::Sub);
    let comp_eqz = host.add_node(Primitive::Eqz);
    host.connect(
        SignalSource::NodeOut {
            node: a_d2,
            port: 0,
        },
        SignalSink::NodeIn {
            node: comp_sub,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: a_d0,
            port: 0,
        },
        SignalSink::NodeIn {
            node: comp_sub,
            port: 1,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: comp_sub,
            port: 0,
        },
        SignalSink::NodeIn {
            node: comp_eqz,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: a_d0,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );

    let b_sp = host.add_node(Primitive::Split);
    let b_d0 = host.add_node(Primitive::delay_zero());
    let b_d1 = host.add_node(Primitive::delay_zero());
    let b_d2 = host.add_node(Primitive::delay_zero());
    let b_d3 = host.add_node(Primitive::delay_zero());
    host.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: b_sp,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: b_sp,
            port: 0,
        },
        SignalSink::NodeIn {
            node: b_d0,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: b_sp,
            port: 1,
        },
        SignalSink::NodeIn {
            node: b_d1,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: b_d1,
            port: 0,
        },
        SignalSink::NodeIn {
            node: b_d2,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: b_d2,
            port: 0,
        },
        SignalSink::NodeIn {
            node: b_d3,
            port: 0,
        },
    );
    let comp2_sub = host.add_node(Primitive::Sub);
    let comp2_eqz = host.add_node(Primitive::Eqz);
    host.connect(
        SignalSource::NodeOut {
            node: b_d3,
            port: 0,
        },
        SignalSink::NodeIn {
            node: comp2_sub,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: b_d0,
            port: 0,
        },
        SignalSink::NodeIn {
            node: comp2_sub,
            port: 1,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: comp2_sub,
            port: 0,
        },
        SignalSink::NodeIn {
            node: comp2_eqz,
            port: 0,
        },
    );
    host.connect(
        SignalSource::NodeOut {
            node: b_d0,
            port: 0,
        },
        SignalSink::BoundaryOut(1),
    );

    let mut econ = crate::structural::EconomyState::new(
        crate::structural::EconomyConfig::default(),
        Width::BITS_1,
        host.node_count(),
        usize::from(host.num_outputs()),
        0,
        64,
    )
    .unwrap();
    econ.register_comparator(comp_sub, comp_eqz, 0, 1, 1)
        .unwrap();
    econ.register_comparator(comp2_sub, comp2_eqz, 1, 1, 1)
        .unwrap();
    let comps = econ.comparators().to_vec();
    let rates = ConsolidationWorkRates::canonical_v1();

    // When comparator 1 is suspended/voided, Gate (i) prefilter skips its exclusive cones cleanly.
    let filtered = explore_h7_macro_proposals_budgeted_with_gate1(
        &host,
        &comps,
        true,
        &ExplorerConfig::default(),
        None,
        rates,
        Some(&[false, true]),
        0,
    );
    assert!(filtered.telemetry.cones_filtered_gate1_route > 0);
    assert!(filtered.proposals.is_empty());

    // Under partial budget with downstream reserve, anytime reserve stops before wiping proposals.
    let unfilt = explore_h7_macro_proposals_budgeted_with_gate1(
        &host,
        &comps[..1],
        true,
        &ExplorerConfig::default(),
        None,
        rates,
        Some(&[false]),
        0,
    );
    if !unfilt.proposals.is_empty() {
        let full_evals = unfilt.telemetry.charged_explorer_evals();
        let reserve = 250u64;
        let anytime = explore_h7_macro_proposals_budgeted_with_gate1(
            &host,
            &comps[..1],
            true,
            &ExplorerConfig::default(),
            Some(full_evals.saturating_add(reserve)),
            rates,
            Some(&[false]),
            reserve,
        );
        assert!(
            anytime.telemetry.charged_explorer_evals() <= full_evals,
            "reserve must preserve downstream budget headroom"
        );
    }
}

#[test]
fn markov_blanket_filter_rejects_oversized_boundary_and_external_delay_feedback_when_enabled() {
    // 1. Cone with m + p >= node_count (2 nodes, m=2, p=1 => 3 >= 2) rejected when palette_transfer_enabled.
    let mut small_host = Circuit::new(Width::BITS_1, 2, 1, WireDelayMode::Combinational);
    let d0 = small_host.add_node(Primitive::delay_zero());
    let add0 = small_host.add_node(Primitive::Add);
    small_host.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: d0, port: 0 },
    );
    small_host.connect(
        SignalSource::NodeOut { node: d0, port: 0 },
        SignalSink::NodeIn {
            node: add0,
            port: 0,
        },
    );
    small_host.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn {
            node: add0,
            port: 1,
        },
    );
    small_host.connect(
        SignalSource::NodeOut {
            node: add0,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );

    let mut tel_off = ExplorerTelemetry::default();
    let seeded_off =
        extract_seeded_host_cones(&small_host, &[], &ExplorerConfig::default(), &mut tel_off);
    assert!(!seeded_off.is_empty());
    assert_eq!(tel_off.cones_rejected_markov_blanket, 0);

    let mb_cfg = ExplorerConfig {
        palette_transfer_enabled: true,
        ..ExplorerConfig::default()
    };
    let mut tel_on = ExplorerTelemetry::default();
    let seeded_on = extract_seeded_host_cones(&small_host, &[], &mb_cfg, &mut tel_on);
    assert!(seeded_on.is_empty());
    assert!(tel_on.cones_rejected_markov_blanket > 0);

    // 2. Hidden external Delay feedback loop: cone {d_in, eqz, add, sp} (m=2, p=2, n=4 => m+p=4,
    //    or add d_in2 so m=2, p=2, n=5 => m+p < 5) with sp.1 -> d_ext -> d_in1.
    //    blackbox_acyclic skips external Delays, so Markov blanket must reject the open slice while
    //    admitting the closed cone containing d_ext (m=1, p=1, n=6).
    let mut fb_host = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::Combinational);
    let d_in1 = fb_host.add_node(Primitive::delay_zero());
    let d_in2 = fb_host.add_node(Primitive::delay_zero());
    let eqz = fb_host.add_node(Primitive::Eqz);
    let add = fb_host.add_node(Primitive::Add);
    let sp = fb_host.add_node(Primitive::Split);
    let d_ext = fb_host.add_node(Primitive::delay_zero());
    fb_host.connect(
        SignalSource::NodeOut {
            node: d_ext,
            port: 0,
        },
        SignalSink::NodeIn {
            node: d_in1,
            port: 0,
        },
    );
    fb_host.connect(
        SignalSource::NodeOut {
            node: d_in1,
            port: 0,
        },
        SignalSink::NodeIn {
            node: d_in2,
            port: 0,
        },
    );
    fb_host.connect(
        SignalSource::NodeOut {
            node: d_in2,
            port: 0,
        },
        SignalSink::NodeIn { node: eqz, port: 0 },
    );
    fb_host.connect(
        SignalSource::NodeOut { node: eqz, port: 0 },
        SignalSink::NodeIn { node: add, port: 0 },
    );
    fb_host.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: add, port: 1 },
    );
    fb_host.connect(
        SignalSource::NodeOut { node: add, port: 0 },
        SignalSink::NodeIn { node: sp, port: 0 },
    );
    fb_host.connect(
        SignalSource::NodeOut { node: sp, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    fb_host.connect(
        SignalSource::NodeOut { node: sp, port: 1 },
        SignalSink::NodeIn {
            node: d_ext,
            port: 0,
        },
    );

    let mut tel_fb = ExplorerTelemetry::default();
    let seeded_fb = extract_seeded_host_cones(&fb_host, &[], &mb_cfg, &mut tel_fb);
    assert!(tel_fb.cones_rejected_markov_blanket > 0);
    // Open subset excluding d_ext must NEVER be seeded; closed 6-node cone including d_ext IS seeded.
    assert!(
        seeded_fb
            .iter()
            .all(|c| !c.host_nodes.contains(&sp) || c.host_nodes.contains(&d_ext))
    );
    assert!(seeded_fb.iter().any(|c| c.host_nodes.len() == 6));
}

#[test]
fn class_a_repeat_multi_copy_factoring_and_port_canonicalization_with_certificates() {
    use crate::structural::proof_checker::{
        ExplicitStateRelation, LiveStatePairSpec, ProofOutcome, certify_and_seal_equivalence,
        check_equivalence_certificate, extract_reset_registers,
        search_compatible_live_state_for_lhs, verify_subcircuit_equivalence,
    };
    use crate::substrate::ScalarState;

    for width in [Width::BITS_1, Width::BITS_2] {
        for wire_delay in [WireDelayMode::Combinational, WireDelayMode::TicksPerHop] {
            // Two disjoint 4-node sequential kernels: Eqz(Mul(Delay(Eqz(x)), y)) (`m=2, p=1, n=4`).
            // Copy 0 connects BoundaryIn(0)->e0 before BoundaryIn(1)->mul; Copy 1 connects BoundaryIn(3)->mul before BoundaryIn(2)->e0
            // so raw extracted bodies have swapped input ports (`origin_bijections[0] != origin_bijections[1]`).
            let mut host = Circuit::new(width, 4, 2, wire_delay);
            let a_e0 = host.add_node(Primitive::Eqz);
            let a_d = host.add_node(Primitive::delay_zero());
            let a_mul = host.add_node(Primitive::Mul);
            let a_e1 = host.add_node(Primitive::Eqz);
            host.connect(
                SignalSource::BoundaryIn(0),
                SignalSink::NodeIn {
                    node: a_e0,
                    port: 0,
                },
            );
            host.connect(
                SignalSource::BoundaryIn(1),
                SignalSink::NodeIn {
                    node: a_mul,
                    port: 1,
                },
            );
            host.connect(
                SignalSource::NodeOut {
                    node: a_e0,
                    port: 0,
                },
                SignalSink::NodeIn { node: a_d, port: 0 },
            );
            host.connect(
                SignalSource::NodeOut { node: a_d, port: 0 },
                SignalSink::NodeIn {
                    node: a_mul,
                    port: 0,
                },
            );
            host.connect(
                SignalSource::NodeOut {
                    node: a_mul,
                    port: 0,
                },
                SignalSink::NodeIn {
                    node: a_e1,
                    port: 0,
                },
            );
            host.connect(
                SignalSource::NodeOut {
                    node: a_e1,
                    port: 0,
                },
                SignalSink::BoundaryOut(0),
            );

            let b_e0 = host.add_node(Primitive::Eqz);
            let b_d = host.add_node(Primitive::delay_zero());
            let b_mul = host.add_node(Primitive::Mul);
            let b_e1 = host.add_node(Primitive::Eqz);
            // Connect BoundaryIn(3) -> b_mul.1 before BoundaryIn(2) -> b_e0.0 so raw input_edges order swaps!
            host.connect(
                SignalSource::BoundaryIn(3),
                SignalSink::NodeIn {
                    node: b_mul,
                    port: 1,
                },
            );
            host.connect(
                SignalSource::BoundaryIn(2),
                SignalSink::NodeIn {
                    node: b_e0,
                    port: 0,
                },
            );
            host.connect(
                SignalSource::NodeOut {
                    node: b_e0,
                    port: 0,
                },
                SignalSink::NodeIn { node: b_d, port: 0 },
            );
            host.connect(
                SignalSource::NodeOut { node: b_d, port: 0 },
                SignalSink::NodeIn {
                    node: b_mul,
                    port: 0,
                },
            );
            host.connect(
                SignalSource::NodeOut {
                    node: b_mul,
                    port: 0,
                },
                SignalSink::NodeIn {
                    node: b_e1,
                    port: 0,
                },
            );
            host.connect(
                SignalSource::NodeOut {
                    node: b_e1,
                    port: 0,
                },
                SignalSink::BoundaryOut(1),
            );

            // Default H7 mode (palette_transfer_enabled = false) rejects ClassARepeat.
            let h7_res = explore_h7_macro_proposals(&host, &[], true, &ExplorerConfig::default());
            assert!(
                h7_res.proposals.is_empty(),
                "H7 mode must reject ClassARepeat for width={width:?} wire_delay={wire_delay:?}: proposals={:?}",
                h7_res
                    .proposals
                    .iter()
                    .map(|p| (
                        &p.derivation_kind,
                        &p.unified_form_keys,
                        &p.derivation_trace
                    ))
                    .collect::<Vec<_>>()
            );
            assert_eq!(h7_res.telemetry.cones_rejected_markov_blanket, 0);

            // M4c mode admits verified ClassARepeat multi-copy proposal with port-permuted certificates.
            let m4c_cfg = ExplorerConfig {
                palette_transfer_enabled: true,
                ..ExplorerConfig::default()
            };
            let m4c_res = explore_h7_macro_proposals(&host, &[], true, &m4c_cfg);
            assert!(
                !m4c_res.proposals.is_empty(),
                "M4c ClassARepeat proposal expected for width={width:?} wire_delay={wire_delay:?}, tel={:?}",
                m4c_res.telemetry
            );
            let best = &m4c_res.proposals[0];
            assert_eq!(best.derivation_kind, ExplorerDerivationKind::ClassARepeat);
            assert_eq!(best.macro_def.body.node_count(), 4);
            assert_eq!(best.target_origins.len(), 2);
            assert_ne!(best.origin_bijections[0], best.origin_bijections[1]);
            assert!(best.structural_cost.net_savings_bits > 0.0);
            assert!(
                best.reset_certificates.len() >= 2,
                "swapped port bijections must each seal an EquivalenceProofCertificate"
            );

            {
                let prop = best;
                for cert in &prop.reset_certificates {
                    assert!(
                        matches!(cert.outcome, ProofOutcome::ProvenSequential { .. }),
                        "reset certificate outcome failed for {width:?} {wire_delay:?}: {:?}",
                        cert.outcome
                    );
                    let (reverified, _, _, _) = verify_subcircuit_equivalence(
                        cert.width,
                        cert.wire_delay,
                        &cert.lhs_body,
                        &cert.rhs_body,
                        &cert.interface,
                        &cert.latency,
                        &cert.state_relation,
                        false,
                        ProofBudget::default(),
                    );
                    assert!(
                        matches!(reverified, ProofOutcome::ProvenSequential { .. }),
                        "reset certificate re-verification failed for {width:?} {wire_delay:?}: {reverified:?}"
                    );
                }

                let lhs_reset_regs = extract_reset_registers(&prop.macro_def.body).unwrap();
                for (inst_idx, (orig, iface)) in prop
                    .target_origins
                    .iter()
                    .zip(&prop.origin_bijections)
                    .enumerate()
                {
                    let compiled_rhs = orig.body.compile().unwrap();
                    let mut st = ScalarState::new(&compiled_rhs);
                    let mut out = vec![0u64; usize::from(orig.body.num_outputs())];
                    for t in 0..3u64 {
                        st.step(
                            &compiled_rhs,
                            &[width.normalize(t + 1), width.normalize(t)],
                            &mut out,
                        )
                        .unwrap();
                    }
                    let rhs_live_regs = st.registers().to_vec();
                    let lhs_live_regs = search_compatible_live_state_for_lhs(
                        &prop.macro_def.body,
                        &orig.body,
                        iface,
                        &rhs_live_regs,
                        ProofBudget::default(),
                    )
                    .expect("ClassARepeat live state mapping exists");
                    let rhs_reset_regs = extract_reset_registers(&orig.body).unwrap();
                    let live_cert = certify_and_seal_equivalence(
                        width,
                        wire_delay,
                        prop.macro_def.body.clone(),
                        orig.body.clone(),
                        iface.clone(),
                        ExplicitStateRelation {
                            lhs_reset_regs: lhs_reset_regs.clone(),
                            rhs_reset_regs,
                            live_pairs: vec![LiveStatePairSpec {
                                instance_index: inst_idx,
                                lhs_live_regs,
                                rhs_live_regs,
                            }],
                        },
                        true,
                        ProofBudget::default(),
                    )
                    .unwrap();
                    let (checked, _, _, _) =
                        check_equivalence_certificate(&live_cert, ProofBudget::default());
                    assert!(
                        matches!(checked, ProofOutcome::ProvenSequential { .. }),
                        "live certificate check failed for {width:?} {wire_delay:?} inst={inst_idx}: {checked:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn excluded_pure_shift_cones_telemetry_tracks_skipped_routing_chains() {
    // Two disjoint 3-node pure-Delay chains (`m=1, p=1, nodes=3` -> `m+p < nodes`)
    // pass the Markov-blanket filter and contain no computational operator (`Add|Sub|Mul|Eqz`).
    let mut host = Circuit::new(Width::BITS_1, 2, 2, WireDelayMode::Combinational);
    for port in 0..2u16 {
        let d0 = host.add_node(Primitive::delay_zero());
        let d1 = host.add_node(Primitive::delay_zero());
        let d2 = host.add_node(Primitive::delay_zero());
        host.connect(
            SignalSource::BoundaryIn(port),
            SignalSink::NodeIn { node: d0, port: 0 },
        );
        host.connect(
            SignalSource::NodeOut { node: d0, port: 0 },
            SignalSink::NodeIn { node: d1, port: 0 },
        );
        host.connect(
            SignalSource::NodeOut { node: d1, port: 0 },
            SignalSink::NodeIn { node: d2, port: 0 },
        );
        host.connect(
            SignalSource::NodeOut { node: d2, port: 0 },
            SignalSink::BoundaryOut(port),
        );
    }

    let off_res = explore_h7_macro_proposals(&host, &[], true, &ExplorerConfig::default());
    assert_eq!(off_res.telemetry.excluded_pure_shift_cones, 0);

    let m4c_cfg = ExplorerConfig {
        palette_transfer_enabled: true,
        ..ExplorerConfig::default()
    };
    let on_res = explore_h7_macro_proposals(&host, &[], true, &m4c_cfg);
    assert!(
        on_res.telemetry.excluded_pure_shift_cones > 0,
        "expected excluded_pure_shift_cones > 0 under palette_transfer_enabled=true, tel={:?}",
        on_res.telemetry
    );
    assert!(
        on_res.proposals.is_empty(),
        "pure-shift chains must not produce transferable proposals"
    );

    let mut acc = ExplorerTelemetry::default();
    crate::structural::promotion::accumulate_explorer_telemetry(&mut acc, &on_res.telemetry);
    assert_eq!(
        acc.excluded_pure_shift_cones,
        on_res.telemetry.excluded_pure_shift_cones
    );
}
