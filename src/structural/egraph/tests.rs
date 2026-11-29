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
