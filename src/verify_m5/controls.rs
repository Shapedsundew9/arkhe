//! Embedded deterministic `G5.2` adversarial rejection & W2 soundness controls (`DR #67`).
//!
//! Runs `adv_trunc_1..adv_trunc_6` and `adv_w2_1..adv_w2_4` deterministically on every `verify-m5`
//! invocation to enforce `100%` `EQZ`/`EXT`/tamper rejection and heterogeneous width-typing safety.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::baselines::{PredictorBaseline, TickBudget};
use crate::env::W1NoiseSpec;
use crate::harness::width_runner::W1_CONSERVATION_TOL;
use crate::harness::width_tasks::{W2TaskFamily, build_coupled_w2_stream, w2_heterogeneous_tasks};
use crate::metrics::mdl::{
    AxiomEntry, AxiomLibrary, MacroDef, MacroNode, Palette, PaletteEntry, TruncLiftError,
    is_ring_fragment_primitive, lift_axiom_entry_in_library_trunc, lift_axiom_entry_trunc,
    lift_macro_def_trunc, lift_palette_entry_trunc, lift_ring_fragment_trunc,
};
use crate::metrics::{
    ExternalStreamMdlScorer, NullCalibratedMdlError, allocate_circuit_description_bits,
};
use crate::rng::SeedBank;
use crate::structural::egraph::canonicalize_body_up_to_ports;
use crate::structural::graph_edit::{
    prune_starved_preserving_healthy_split_branches, splice_comparator_onto_port,
};
use crate::structural::proof_checker::{
    CertTruncLiftError, ExplicitStateRelation, LiveStatePairSpec, PortBijectionSpec, ProofBudget,
    ProofOutcome, ProofPhase, certify_and_seal_equivalence,
    certify_and_seal_equivalence_with_isomorphism, check_equivalence_certificate,
    lift_axiom_library_trunc, lift_equivalence_certificate_trunc, verify_axiom_library,
};
use crate::structural::sleep::{SleepSchedule, verify_epistemic_mdl_conservation};
use crate::structural::{ArkheLearner, EconomyConfig, EditableCircuit, GrowthConfig};
use crate::substrate::{
    Circuit, Edge, NodeId, Primitive, ScalarState, SignalSink, SignalSource, Width, WireDelayMode,
};

/// Result of one deterministic `G5.2` adversarial control check.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct M5ControlCheck {
    pub id: String,
    pub description: String,
    pub passed: bool,
    pub detail: String,
}

/// Aggregated summary of all `10` deterministic `G5.2` adversarial controls (`adv_trunc_1..6`, `adv_w2_1..4`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct M5ControlsSummary {
    pub all_passed: bool,
    pub total_checks: usize,
    pub passed_checks: usize,
    pub eqz_ext_rejections_missed: u64,
    pub checks: Vec<M5ControlCheck>,
}

fn w(bits: u8) -> Width {
    Width::new(bits).expect("valid control width")
}

fn build_eqz_circuit(width: Width) -> Circuit {
    let mut c = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
    let eqz = c.add_node(Primitive::Eqz);
    c.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: eqz, port: 0 },
    )
    .connect(
        SignalSource::NodeOut { node: eqz, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    c
}

fn build_ring_comb_circuit(width: Width) -> Circuit {
    let mut c = Circuit::new(width, 2, 1, WireDelayMode::Combinational);
    let s0 = c.add_node(Primitive::Split);
    let s1 = c.add_node(Primitive::Split);
    let add = c.add_node(Primitive::Add);
    let sub = c.add_node(Primitive::Sub);
    let mul = c.add_node(Primitive::Mul);
    c.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: s0, port: 0 },
    )
    .connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn { node: s1, port: 0 },
    )
    .connect(
        SignalSource::NodeOut { node: s0, port: 0 },
        SignalSink::NodeIn { node: add, port: 0 },
    )
    .connect(
        SignalSource::NodeOut { node: s1, port: 0 },
        SignalSink::NodeIn { node: add, port: 1 },
    )
    .connect(
        SignalSource::NodeOut { node: s0, port: 1 },
        SignalSink::NodeIn { node: sub, port: 0 },
    )
    .connect(
        SignalSource::NodeOut { node: s1, port: 1 },
        SignalSink::NodeIn { node: sub, port: 1 },
    )
    .connect(
        SignalSource::NodeOut { node: add, port: 0 },
        SignalSink::NodeIn { node: mul, port: 0 },
    )
    .connect(
        SignalSource::NodeOut { node: sub, port: 0 },
        SignalSink::NodeIn { node: mul, port: 1 },
    )
    .connect(
        SignalSource::NodeOut { node: mul, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    c
}

fn build_ring_stateful_circuit(width: Width, init_a: u64, init_b: u64) -> Circuit {
    let mut c = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
    let s0 = c.add_node(Primitive::Split);
    let s1 = c.add_node(Primitive::Split);
    let d0 = c.add_node(Primitive::Delay { init: init_a });
    let d1 = c.add_node(Primitive::Delay { init: init_b });
    let mul = c.add_node(Primitive::Mul);
    let add = c.add_node(Primitive::Add);
    c.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: s0, port: 0 },
    )
    .connect(
        SignalSource::NodeOut { node: s0, port: 0 },
        SignalSink::NodeIn { node: d0, port: 0 },
    )
    .connect(
        SignalSource::NodeOut { node: s0, port: 1 },
        SignalSink::NodeIn { node: s1, port: 0 },
    )
    .connect(
        SignalSource::NodeOut { node: s1, port: 0 },
        SignalSink::NodeIn { node: d1, port: 0 },
    )
    .connect(
        SignalSource::NodeOut { node: d0, port: 0 },
        SignalSink::NodeIn { node: mul, port: 0 },
    )
    .connect(
        SignalSource::NodeOut { node: d1, port: 0 },
        SignalSink::NodeIn { node: mul, port: 1 },
    )
    .connect(
        SignalSource::NodeOut { node: mul, port: 0 },
        SignalSink::NodeIn { node: add, port: 0 },
    )
    .connect(
        SignalSource::NodeOut { node: s1, port: 1 },
        SignalSink::NodeIn { node: add, port: 1 },
    )
    .connect(
        SignalSource::NodeOut { node: add, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    c
}

fn adv_trunc_1_check() -> M5ControlCheck {
    let (w4, w2) = (w(4), w(2));
    let eqz_c = build_eqz_circuit(w4);
    let def = MacroDef {
        name: "eqz_l1".to_owned(),
        input_arity: 1,
        output_arity: 1,
        wire_delay: WireDelayMode::Combinational,
        body: eqz_c.clone(),
    };
    let cert_ok = certify_and_seal_equivalence(
        w4,
        WireDelayMode::Combinational,
        eqz_c.clone(),
        eqz_c.clone(),
        PortBijectionSpec {
            in_perm_rhs_to_lhs: vec![0],
            out_perm_rhs_to_lhs: vec![0],
        },
        ExplicitStateRelation {
            lhs_reset_regs: vec![],
            rhs_reset_regs: vec![],
            live_pairs: vec![],
        },
        false,
        ProofBudget::default(),
    );
    let rejected = matches!(
        lift_ring_fragment_trunc(&eqz_c, w2),
        Err(TruncLiftError::NonRingPrimitive {
            primitive: Primitive::Eqz,
            ..
        })
    ) && matches!(
        lift_macro_def_trunc(&def, w2),
        Err(TruncLiftError::NonRingPrimitive {
            primitive: Primitive::Eqz,
            ..
        })
    ) && matches!(
        lift_palette_entry_trunc(&PaletteEntry::level1(def.clone()), w2),
        Err(TruncLiftError::NonRingPrimitive {
            primitive: Primitive::Eqz,
            ..
        })
    ) && matches!(
        lift_axiom_entry_trunc(&AxiomEntry::from_level1(def, None, 0), w2),
        Err(TruncLiftError::NonRingPrimitive {
            primitive: Primitive::Eqz,
            ..
        })
    ) && cert_ok.is_ok_and(|cert| {
        matches!(
            lift_equivalence_certificate_trunc(&cert, w2, ProofBudget::default()),
            Err(CertTruncLiftError::RingLift(
                TruncLiftError::NonRingPrimitive {
                    primitive: Primitive::Eqz,
                    ..
                }
            ))
        )
    });
    M5ControlCheck {
        id: "adv_trunc_1".to_owned(),
        description: "Direct EQZ in Level-1 macro/circuit/certificate rejected under TRUNC lift"
            .to_owned(),
        passed: rejected,
        detail: if rejected {
            "all 5 EQZ lift paths rejected".to_owned()
        } else {
            "at least one EQZ lift path was not rejected".to_owned()
        },
    }
}

fn adv_trunc_2_check() -> M5ControlCheck {
    let (w2, w4, w8) = (w(2), w(4), w(8));
    let ring_ok = is_ring_fragment_primitive(Primitive::Add)
        && is_ring_fragment_primitive(Primitive::Sub)
        && is_ring_fragment_primitive(Primitive::Mul)
        && is_ring_fragment_primitive(Primitive::Delay { init: 0 })
        && is_ring_fragment_primitive(Primitive::Split)
        && !is_ring_fragment_primitive(Primitive::Eqz)
        && !is_ring_fragment_primitive(Primitive::Trunc { dst_width: w2 })
        && !is_ring_fragment_primitive(Primitive::Ext { dst_width: w4 });
    let c4 = build_ring_comb_circuit(w4);
    let c2 = build_ring_comb_circuit(w2);
    let cert4 = certify_and_seal_equivalence(
        w4,
        WireDelayMode::Combinational,
        c4.clone(),
        c4.clone(),
        PortBijectionSpec {
            in_perm_rhs_to_lhs: vec![0, 1],
            out_perm_rhs_to_lhs: vec![0],
        },
        ExplicitStateRelation {
            lhs_reset_regs: vec![],
            rhs_reset_regs: vec![],
            live_pairs: vec![],
        },
        false,
        ProofBudget::default(),
    );
    let dir_rejected = matches!(
        lift_ring_fragment_trunc(&c4, w4),
        Err(TruncLiftError::InvalidWidthDirection { .. })
    ) && matches!(
        lift_ring_fragment_trunc(&c4, w8),
        Err(TruncLiftError::InvalidWidthDirection { .. })
    ) && matches!(
        lift_ring_fragment_trunc(&c2, w4),
        Err(TruncLiftError::InvalidWidthDirection { .. })
    ) && cert4.is_ok_and(|c| {
        matches!(
            lift_equivalence_certificate_trunc(&c, w4, ProofBudget::default()),
            Err(CertTruncLiftError::InvalidWidthDirection { .. })
        ) && matches!(
            lift_equivalence_certificate_trunc(&c, w8, ProofBudget::default()),
            Err(CertTruncLiftError::InvalidWidthDirection { .. })
        )
    });
    let passed = ring_ok && dir_rejected;
    M5ControlCheck {
        id: "adv_trunc_2".to_owned(),
        description: "Invalid width direction (k'<=k) and non-ring primitive guard rejected"
            .to_owned(),
        passed,
        detail: if passed {
            "ring guard and width direction checks enforced".to_owned()
        } else {
            "width direction or ring guard failure".to_owned()
        },
    }
}

fn adv_trunc_3_check() -> M5ControlCheck {
    let (w4, w2) = (w(4), w(2));
    let budget = ProofBudget::default();
    let mut palette = Palette::new();
    let Ok(eqz_id) = palette.push_level1(MacroDef {
        name: "callee_eqz".to_owned(),
        input_arity: 1,
        output_arity: 1,
        wire_delay: WireDelayMode::Combinational,
        body: build_eqz_circuit(w4),
    }) else {
        return M5ControlCheck {
            id: "adv_trunc_3".to_owned(),
            description: "Level-2 transitive EQZ callee rejected".to_owned(),
            passed: false,
            detail: "palette push_level1 failed".to_owned(),
        };
    };
    let Ok(l2_id) = palette.push_hierarchical(
        "caller_ring_shell_calling_eqz",
        w4,
        2,
        1,
        WireDelayMode::Combinational,
        vec![
            MacroNode::Call { macro_id: eqz_id },
            MacroNode::Primitive(Primitive::Add),
        ],
        vec![
            Edge {
                src: SignalSource::BoundaryIn(0),
                dst: SignalSink::NodeIn {
                    node: NodeId(0),
                    port: 0,
                },
                hops: 0,
            },
            Edge {
                src: SignalSource::NodeOut {
                    node: NodeId(0),
                    port: 0,
                },
                dst: SignalSink::NodeIn {
                    node: NodeId(1),
                    port: 0,
                },
                hops: 0,
            },
            Edge {
                src: SignalSource::BoundaryIn(1),
                dst: SignalSink::NodeIn {
                    node: NodeId(1),
                    port: 1,
                },
                hops: 0,
            },
            Edge {
                src: SignalSource::NodeOut {
                    node: NodeId(1),
                    port: 0,
                },
                dst: SignalSink::BoundaryOut(0),
                hops: 0,
            },
        ],
    ) else {
        return M5ControlCheck {
            id: "adv_trunc_3".to_owned(),
            description: "Level-2 transitive EQZ callee rejected".to_owned(),
            passed: false,
            detail: "palette push_hierarchical failed".to_owned(),
        };
    };
    let mut lib = AxiomLibrary::new(true);
    for pe in palette.entries {
        lib.entries.push(AxiomEntry {
            expanded_node_count: pe.def.body.node_count(),
            def: pe.def,
            hierarchical_body: pe.hierarchical_body,
            reuse_depth: pe.reuse_depth,
            source_family: None,
            last_active_tick: 0,
            idle_since_tick: None,
            active_call_count: 0,
        });
    }
    let mut disguised = lib.clone();
    disguised.entries[l2_id].def.body = build_ring_comb_circuit(w4);
    disguised.entries[l2_id].expanded_node_count = disguised.entries[l2_id].def.body.node_count();
    let passed = lift_axiom_entry_in_library_trunc(&lib, l2_id, w2).is_err()
        && matches!(
            lift_axiom_entry_in_library_trunc(&disguised, l2_id, w2),
            Err(TruncLiftError::TransitiveNonRingCallee { .. })
        )
        && verify_axiom_library(&lib, budget)
            .and_then(|certs| {
                lift_axiom_library_trunc(&lib, &certs, w2, budget).map_err(|e| format!("{e:?}"))
            })
            .is_ok_and(|lifted| {
                lifted.id_map == vec![None, None]
                    && lifted.counters.trunc_lifts_rejected_non_ring == 2
                    && lifted.counters.trunc_lifts_verified == 0
                    && lifted.library.is_empty()
            });
    M5ControlCheck {
        id: "adv_trunc_3".to_owned(),
        description: "Level-2 transitive EQZ callee (including disguised shell) rejected"
            .to_owned(),
        passed,
        detail: if passed {
            "transitive EQZ callees rejected".to_owned()
        } else {
            "transitive EQZ check failed".to_owned()
        },
    }
}

fn adv_trunc_4_check() -> M5ControlCheck {
    let (w4, w2) = (w(4), w(2));
    let budget = ProofBudget::default();
    let c4 = build_ring_stateful_circuit(w4, 3, 5);
    let Ok(cs) = c4.compile() else {
        return M5ControlCheck {
            id: "adv_trunc_4".to_owned(),
            description: "Unmasked DELAY init and state_relation rejected".to_owned(),
            passed: false,
            detail: "compile failed".to_owned(),
        };
    };
    let Ok(cert4) = certify_and_seal_equivalence(
        w4,
        WireDelayMode::Combinational,
        c4.clone(),
        c4,
        PortBijectionSpec {
            in_perm_rhs_to_lhs: vec![0],
            out_perm_rhs_to_lhs: vec![0],
        },
        ExplicitStateRelation {
            lhs_reset_regs: ScalarState::new(&cs).registers().to_vec(),
            rhs_reset_regs: ScalarState::new(&cs).registers().to_vec(),
            live_pairs: vec![LiveStatePairSpec {
                instance_index: 0,
                lhs_live_regs: vec![2, 4],
                rhs_live_regs: vec![2, 4],
            }],
        },
        true,
        budget,
    ) else {
        return M5ControlCheck {
            id: "adv_trunc_4".to_owned(),
            description: "Unmasked DELAY init and state_relation rejected".to_owned(),
            passed: false,
            detail: "certify failed".to_owned(),
        };
    };
    let mut json_val = serde_json::to_value(&cert4).expect("serialize cert4");
    json_val["lhs_body"]["nodes"][2] = serde_json::json!({ "Delay": { "init": 19 } });
    let tampered_src: crate::structural::proof_checker::EquivalenceProofCertificate =
        serde_json::from_value(json_val).expect("deserialize tampered cert");
    let src_rejected = matches!(
        lift_ring_fragment_trunc(&tampered_src.lhs_body, w2),
        Err(TruncLiftError::UnmaskedDelayInit { init: 19, .. })
    ) && matches!(
        lift_equivalence_certificate_trunc(&tampered_src, w2, budget),
        Err(CertTruncLiftError::InvalidState(_))
    );

    let lifted_ok = lift_equivalence_certificate_trunc(&cert4, w2, budget).is_ok_and(|lc| {
        let mut lj = serde_json::to_value(&lc).expect("serialize lifted");
        lj["lhs_body"]["nodes"][2] = serde_json::json!({ "Delay": { "init": 7 } });
        let tampered_lifted: crate::structural::proof_checker::EquivalenceProofCertificate =
            serde_json::from_value(lj).expect("deserialize tampered lifted");
        let (out, _, _, _) = check_equivalence_certificate(&tampered_lifted, budget);
        matches!(out, ProofOutcome::Incompatible { .. })
    });

    let mut bad_state = cert4;
    bad_state.state_relation.live_pairs[0].lhs_live_regs[0] = 99;
    let state_rejected = matches!(
        lift_equivalence_certificate_trunc(&bad_state, w2, budget),
        Err(CertTruncLiftError::InvalidState(_))
    );
    let passed = src_rejected && lifted_ok && state_rejected;
    M5ControlCheck {
        id: "adv_trunc_4".to_owned(),
        description: "Unmasked DELAY init and out-of-range state relation rejected".to_owned(),
        passed,
        detail: if passed {
            "unmasked delay init and state checks enforced".to_owned()
        } else {
            "unmasked delay/state check failed".to_owned()
        },
    }
}

fn adv_trunc_5_check() -> M5ControlCheck {
    let (w4, w2) = (w(4), w(2));
    let budget = ProofBudget::default();
    let c4 = build_ring_comb_circuit(w4);
    let Ok(mut cert) = certify_and_seal_equivalence(
        w4,
        WireDelayMode::Combinational,
        c4.clone(),
        c4,
        PortBijectionSpec {
            in_perm_rhs_to_lhs: vec![0, 1],
            out_perm_rhs_to_lhs: vec![0],
        },
        ExplicitStateRelation {
            lhs_reset_regs: vec![],
            rhs_reset_regs: vec![],
            live_pairs: vec![],
        },
        false,
        budget,
    ) else {
        return M5ControlCheck {
            id: "adv_trunc_5".to_owned(),
            description: "Width-tampered certificate rejected".to_owned(),
            passed: false,
            detail: "certify failed".to_owned(),
        };
    };
    cert.rhs_body = build_ring_comb_circuit(w2);
    let mut lib = AxiomLibrary::new(true);
    lib.entries.push(AxiomEntry::from_level1(
        MacroDef {
            name: "m_comb".to_owned(),
            input_arity: 2,
            output_arity: 1,
            wire_delay: WireDelayMode::Combinational,
            body: build_ring_comb_circuit(w4),
        },
        None,
        0,
    ));
    let passed = matches!(
        lift_equivalence_certificate_trunc(&cert, w2, budget),
        Err(CertTruncLiftError::WidthMismatch(_))
    ) && matches!(
        lift_axiom_library_trunc(&lib, &[cert], w2, budget),
        Err(CertTruncLiftError::WidthMismatch(_))
    );
    M5ControlCheck {
        id: "adv_trunc_5".to_owned(),
        description: "Width-tampered certificate and library rejected".to_owned(),
        passed,
        detail: if passed {
            "width tamper rejected".to_owned()
        } else {
            "width tamper was not rejected".to_owned()
        },
    }
}

fn adv_trunc_6_check() -> M5ControlCheck {
    let (w4, w2) = (w(4), w(2));
    let budget = ProofBudget::default();
    let c4 = build_ring_stateful_circuit(w4, 3, 5);
    let Ok(cs) = c4.compile() else {
        return M5ControlCheck {
            id: "adv_trunc_6".to_owned(),
            description: "Isomorphism/state/outcome tampered certificate rejected".to_owned(),
            passed: false,
            detail: "compile failed".to_owned(),
        };
    };
    let Ok(iso_cert) = certify_and_seal_equivalence_with_isomorphism(
        w4,
        WireDelayMode::Combinational,
        c4.clone(),
        c4,
        PortBijectionSpec {
            in_perm_rhs_to_lhs: vec![0],
            out_perm_rhs_to_lhs: vec![0],
        },
        ExplicitStateRelation {
            lhs_reset_regs: ScalarState::new(&cs).registers().to_vec(),
            rhs_reset_regs: ScalarState::new(&cs).registers().to_vec(),
            live_pairs: vec![LiveStatePairSpec {
                instance_index: 0,
                lhs_live_regs: vec![2, 4],
                rhs_live_regs: vec![2, 4],
            }],
        },
        true,
        budget,
        true,
        None,
    ) else {
        return M5ControlCheck {
            id: "adv_trunc_6".to_owned(),
            description: "Isomorphism/state/outcome tampered certificate rejected".to_owned(),
            passed: false,
            detail: "certify failed".to_owned(),
        };
    };

    let mut bad_perm = iso_cert.clone();
    bad_perm.node_perm_rhs_to_lhs = Some(vec![1, 0, 2, 3, 4, 5]);
    let mut bad_live = iso_cert.clone();
    bad_live.state_relation.live_pairs[0].lhs_live_regs[0] = 6;
    let mut bad_reset = iso_cert.clone();
    bad_reset.state_relation.lhs_reset_regs[0] ^= 1;

    let mut outcome_ok = true;
    for non_proven in [
        ProofOutcome::Unknown {
            reason: "tampered".to_owned(),
            transitions_checked: 0,
            product_states_visited: 0,
        },
        ProofOutcome::Incompatible {
            detail: "tampered".to_owned(),
        },
        ProofOutcome::Refuted {
            phase: ProofPhase::Combinational,
            tick: 0,
            input_vec_rhs: vec![0],
            expected_lhs_in_rhs_order: vec![0],
            actual_rhs: vec![1],
            detail: "tampered".to_owned(),
        },
    ] {
        let mut bad_out = iso_cert.clone();
        bad_out.outcome = non_proven;
        outcome_ok &= matches!(
            lift_equivalence_certificate_trunc(&bad_out, w2, budget),
            Err(CertTruncLiftError::UnprovenSourceCertificate(_))
        );
    }

    let passed = matches!(
        lift_equivalence_certificate_trunc(&bad_perm, w2, budget),
        Err(CertTruncLiftError::SourceVerificationFailed(_))
    ) && matches!(
        lift_equivalence_certificate_trunc(&bad_live, w(1), budget),
        Err(CertTruncLiftError::SourceVerificationFailed(_))
    ) && matches!(
        lift_equivalence_certificate_trunc(&bad_reset, w2, budget),
        Err(CertTruncLiftError::SourceVerificationFailed(_))
    ) && outcome_ok;
    M5ControlCheck {
        id: "adv_trunc_6".to_owned(),
        description: "Tampered permutation, live/reset state, and non-proven outcome rejected"
            .to_owned(),
        passed,
        detail: if passed {
            "all certificate tamper vectors rejected".to_owned()
        } else {
            "certificate tamper vector escaped rejection".to_owned()
        },
    }
}

fn adv_w2_1_check() -> M5ControlCheck {
    let (w2, w8) = (w(2), w(8));
    let mut wide_to_narrow =
        Circuit::new_heterogeneous(vec![w8], vec![w2], WireDelayMode::Combinational);
    wide_to_narrow.connect(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0));
    let mut narrow_to_wide =
        Circuit::new_heterogeneous(vec![w2], vec![w8], WireDelayMode::Combinational);
    narrow_to_wide.connect(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0));

    let mut c = Circuit::new_heterogeneous(vec![w2, w8], vec![w2], WireDelayMode::Combinational);
    let d2 = c.add_node_with_width(Primitive::Delay { init: 1 }, w2);
    let sp2 = c.add_node_with_width(Primitive::Split, w2);
    let d8 = c.add_node_with_width(Primitive::Delay { init: 5 }, w8);
    let sp8 = c.add_node_with_width(Primitive::Split, w8);
    let sub8 = c.add_node_with_width(Primitive::Sub, w8);
    let eqz8 = c.add_node_with_width(Primitive::Eqz, w8);
    c.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: d2, port: 0 },
    )
    .connect(
        SignalSource::NodeOut { node: d2, port: 0 },
        SignalSink::NodeIn { node: sp2, port: 0 },
    )
    .connect(
        SignalSource::NodeOut { node: sp2, port: 0 },
        SignalSink::BoundaryOut(0),
    )
    .connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn { node: sp8, port: 0 },
    )
    .connect(
        SignalSource::NodeOut { node: sp8, port: 0 },
        SignalSink::NodeIn { node: d8, port: 0 },
    )
    .connect(
        SignalSource::NodeOut { node: sp8, port: 1 },
        SignalSink::NodeIn {
            node: sub8,
            port: 0,
        },
    )
    .connect(
        SignalSource::NodeOut { node: d8, port: 0 },
        SignalSink::NodeIn {
            node: sub8,
            port: 1,
        },
    )
    .connect(
        SignalSource::NodeOut {
            node: sub8,
            port: 0,
        },
        SignalSink::NodeIn {
            node: eqz8,
            port: 0,
        },
    );
    let comp_rejected = EditableCircuit::new(c, EconomyConfig::default())
        .is_ok_and(|mut ed| ed.register_comparator(sub8, eqz8, 0, 1, 2).is_err());

    let mut ext_trunc =
        Circuit::new_heterogeneous(vec![w8], vec![w8], WireDelayMode::Combinational);
    let tr = ext_trunc.add_node_with_width(Primitive::Trunc { dst_width: w2 }, w8);
    let ex = ext_trunc.add_node_with_width(Primitive::Ext { dst_width: w8 }, w2);
    ext_trunc
        .connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: tr, port: 0 },
        )
        .connect(
            SignalSource::NodeOut { node: tr, port: 0 },
            SignalSink::NodeIn { node: ex, port: 0 },
        )
        .connect(
            SignalSource::NodeOut { node: ex, port: 0 },
            SignalSink::BoundaryOut(0),
        );
    let asym_ok = ext_trunc.compile().is_ok_and(|comp| {
        let mut st = ScalarState::new(&comp);
        let mut out = [0u64; 1];
        st.step(&comp, &[0x2A], &mut out).is_ok() && out[0] == (0x2A & 0b11) && out[0] != 0x2A
    });

    let passed = wide_to_narrow.compile().is_err()
        && narrow_to_wide.compile().is_err()
        && comp_rejected
        && asym_ok;
    M5ControlCheck {
        id: "adv_w2_1".to_owned(),
        description: "Cross-width wire/comparator mismatches and EXT(TRUNC) asymmetry enforced"
            .to_owned(),
        passed,
        detail: if passed {
            "width typing and EXT/TRUNC asymmetry verified".to_owned()
        } else {
            "W2 width typing or asymmetry check failed".to_owned()
        },
    }
}

fn adv_w2_2_check() -> M5ControlCheck {
    let (w2, w8) = (w(2), w(8));
    let mut c =
        Circuit::new_heterogeneous(vec![w8, w2], vec![w2, w8], WireDelayMode::Combinational);
    let tr = c.add_node_with_width(Primitive::Trunc { dst_width: w2 }, w8);
    let ex = c.add_node_with_width(Primitive::Ext { dst_width: w8 }, w2);
    let dead_d = c.add_node_with_width(Primitive::Delay { init: 1 }, w8);
    let sp_w8 = c.add_node_with_width(Primitive::Split, w8);
    c.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: sp_w8,
            port: 0,
        },
    )
    .connect(
        SignalSource::NodeOut {
            node: sp_w8,
            port: 0,
        },
        SignalSink::NodeIn { node: tr, port: 0 },
    )
    .connect(
        SignalSource::NodeOut {
            node: sp_w8,
            port: 1,
        },
        SignalSink::NodeIn {
            node: dead_d,
            port: 0,
        },
    )
    .connect(
        SignalSource::NodeOut { node: tr, port: 0 },
        SignalSink::BoundaryOut(0),
    )
    .connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn { node: ex, port: 0 },
    )
    .connect(
        SignalSource::NodeOut { node: ex, port: 0 },
        SignalSink::BoundaryOut(1),
    );
    let starved = BTreeSet::from([tr, ex, dead_d]);
    let prune_ok = prune_starved_preserving_healthy_split_branches(&c, &starved, &BTreeSet::new())
        .is_none_or(|(pruned, _)| {
            pruned.compile().is_ok()
                && pruned
                    .edges()
                    .iter()
                    .all(|e| pruned.source_width(e.src) == pruned.sink_width(e.dst))
        });

    let mut comp_c =
        Circuit::new_heterogeneous(vec![w8, w2], vec![w2], WireDelayMode::Combinational);
    let c_tr = comp_c.add_node_with_width(Primitive::Trunc { dst_width: w2 }, w8);
    comp_c
        .connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: c_tr,
                port: 0,
            },
        )
        .connect(
            SignalSource::NodeOut {
                node: c_tr,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        );
    let splice_ok = splice_comparator_onto_port(&mut comp_c, 0, SignalSource::BoundaryIn(1))
        .is_some_and(|sp| {
            comp_c.node_input_width(sp.sub_node) == w2
                && comp_c.node_input_width(sp.eqz_node) == w2
                && comp_c.compile().is_ok()
        });

    let mut het_ring =
        Circuit::new_heterogeneous(vec![w2, w8], vec![w2, w8], WireDelayMode::Combinational);
    het_ring
        .connect(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0))
        .connect(SignalSource::BoundaryIn(1), SignalSink::BoundaryOut(1));
    let lift_rejected = matches!(
        lift_ring_fragment_trunc(&c, Width::BITS_1),
        Err(TruncLiftError::NonRingPrimitive { .. })
    ) && matches!(
        lift_ring_fragment_trunc(&het_ring, Width::BITS_1),
        Err(TruncLiftError::InvalidStructure(_))
    );

    let passed = c.compile().is_ok() && prune_ok && splice_ok && lift_rejected;
    M5ControlCheck {
        id: "adv_w2_2".to_owned(),
        description: "W2 pruning preserves typing and TRUNC lifting rejects het/conv circuits"
            .to_owned(),
        passed,
        detail: if passed {
            "pruning, comparator splicing, and TRUNC exclusion verified".to_owned()
        } else {
            "W2 pruning or TRUNC exclusion failed".to_owned()
        },
    }
}

fn adv_w2_3_check() -> M5ControlCheck {
    let (w2, w8) = (w(2), w(8));
    let mut scorer = ExternalStreamMdlScorer::new(vec![w2, w8]);
    let port_mismatch_err = matches!(
        scorer.observe_tick(&[1], &[1, 10]),
        Err(NullCalibratedMdlError::PortCountMismatch {
            expected: 2,
            actual: 1
        })
    ) && scorer.observe_tick(&[1, 10], &[1, 10]).is_ok();

    let mut het = Circuit::new_heterogeneous(vec![w2, w8], vec![w8], WireDelayMode::Combinational);
    let ex = het.add_node_with_width(Primitive::Ext { dst_width: w8 }, w2);
    let add = het.add_node_with_width(Primitive::Add, w8);
    het.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: ex, port: 0 },
    )
    .connect(
        SignalSource::NodeOut { node: ex, port: 0 },
        SignalSink::NodeIn { node: add, port: 0 },
    )
    .connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn { node: add, port: 1 },
    )
    .connect(
        SignalSource::NodeOut { node: add, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    let bd = scorer.breakdown(&het, 0.0, 0, true);
    let alloc = allocate_circuit_description_bits(&het, 0, true);

    let cons_ok = w2_heterogeneous_tasks()
        .into_iter()
        .find(|t| t.family == W2TaskFamily::MultiChannelMixedBank && t.noise != W1NoiseSpec::Clean)
        .and_then(|task| build_coupled_w2_stream(&task, 19).ok())
        .is_some_and(|stream| {
            ArkheLearner::new_heterogeneous_with_config(
                vec![w2, w8, w8],
                vec![w2, w8, w8],
                WireDelayMode::Combinational,
                EconomyConfig::default(),
                GrowthConfig {
                    heterogeneous_width_enabled: true,
                    sleep_schedule: SleepSchedule::ConsistencyReplay,
                    ..GrowthConfig::default()
                },
                SeedBank::new(19),
            )
            .is_ok_and(|mut learner| {
                learner.enable_epistemic_audit();
                let mut budget = TickBudget::new(u64::MAX / 4);
                for ow in stream.observed_words.iter().take(400) {
                    let _ = learner.predict(&mut budget);
                    let frame = [
                        w2.normalize(ow[0]),
                        w8.normalize(ow[1]),
                        w8.normalize(ow[2]),
                    ];
                    let _ = learner.observe(&frame, &mut budget);
                }
                learner.take_epistemic_audit().is_some_and(|audit| {
                    let rep = verify_epistemic_mdl_conservation(
                        &audit,
                        &learner,
                        learner.compute_ledger().total_substrate_ticks(),
                    );
                    let err = rep
                        .flux_mdl_err_bits_per_symbol
                        .max(rep.energy_flux_err_bits_per_symbol);
                    err.is_finite() && err <= W1_CONSERVATION_TOL
                })
            })
        });

    let passed = port_mismatch_err
        && bd.width_tag_and_conv_bits > 0.0
        && bd.trunc_ext_nodes == 1
        && alloc.unowned_bits == 0.0
        && cons_ok;
    M5ControlCheck {
        id: "adv_w2_3".to_owned(),
        description: "External MDL anti-evasion, unowned_bits==0, and W2 epistemic conservation"
            .to_owned(),
        passed,
        detail: if passed {
            "external MDL tags and W2 conservation verified".to_owned()
        } else {
            "W2 MDL anti-evasion or conservation check failed".to_owned()
        },
    }
}

fn adv_w2_4_check() -> M5ControlCheck {
    let (w2, w8) = (w(2), w(8));
    let flag_ok = w2_heterogeneous_tasks()
        .into_iter()
        .find(|t| t.id == "W2:trunc_coupling:k2_k8:clean")
        .and_then(|task| build_coupled_w2_stream(&task, 3).ok())
        .is_some_and(|stream| {
            ArkheLearner::new_heterogeneous_with_config(
                stream.channel_widths.clone(),
                stream.channel_widths.clone(),
                WireDelayMode::Combinational,
                EconomyConfig::default(),
                GrowthConfig::default(),
                SeedBank::new(3),
            )
            .is_ok_and(|mut gated| {
                let mut budget = TickBudget::new(u64::MAX / 4);
                for ow in stream.observed_words.iter().take(400) {
                    let _ = gated.predict(&mut budget);
                    let _ = gated.observe(ow, &mut budget);
                }
                let trunc_ext_count = gated
                    .editable()
                    .circuit()
                    .nodes()
                    .iter()
                    .filter(|p| matches!(p, Primitive::Trunc { .. } | Primitive::Ext { .. }))
                    .count();
                trunc_ext_count == 0 && gated.editable().circuit().compile().is_ok()
            })
        });

    let mut het = Circuit::new_heterogeneous(vec![w8], vec![w2], WireDelayMode::Combinational);
    let tr = het.add_node_with_width(Primitive::Trunc { dst_width: w2 }, w8);
    het.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: tr, port: 0 },
    )
    .connect(
        SignalSource::NodeOut { node: tr, port: 0 },
        SignalSink::BoundaryOut(0),
    );
    let mut hom = Circuit::new(w2, 1, 1, WireDelayMode::Combinational);
    hom.connect(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0));
    let (k_het, canon_het, _, _) = canonicalize_body_up_to_ports(&het);
    let (k_hom, _, _, _) = canonicalize_body_up_to_ports(&hom);
    let passed = flag_ok && k_het != k_hom && canon_het.compile().is_ok();
    M5ControlCheck {
        id: "adv_w2_4".to_owned(),
        description: "heterogeneous_width_enabled gate and canonical key isolation".to_owned(),
        passed,
        detail: if passed {
            "flag gate and canonical key separation verified".to_owned()
        } else {
            "flag gate or canonical isolation failed".to_owned()
        },
    }
}

/// Executes all `10` deterministic `G5.2` adversarial controls (`adv_trunc_1..6`, `adv_w2_1..4`).
#[must_use]
pub fn run_m5_embedded_controls() -> M5ControlsSummary {
    let checks = vec![
        adv_trunc_1_check(),
        adv_trunc_2_check(),
        adv_trunc_3_check(),
        adv_trunc_4_check(),
        adv_trunc_5_check(),
        adv_trunc_6_check(),
        adv_w2_1_check(),
        adv_w2_2_check(),
        adv_w2_3_check(),
        adv_w2_4_check(),
    ];
    let total_checks = checks.len();
    let passed_checks = checks.iter().filter(|c| c.passed).count();
    let eqz_ext_rejections_missed = (total_checks - passed_checks) as u64;
    M5ControlsSummary {
        all_passed: eqz_ext_rejections_missed == 0,
        total_checks,
        passed_checks,
        eqz_ext_rejections_missed,
        checks,
    }
}
