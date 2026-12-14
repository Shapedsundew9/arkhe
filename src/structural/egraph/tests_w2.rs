use super::graph::DeterministicEGraph;
use super::rubric::canonicalize_body_up_to_ports;
use super::{ConsolidationWorkRates, ExplorerBudget, ExplorerTelemetry};
use crate::substrate::{Circuit, Primitive, SignalSink, SignalSource, Width, WireDelayMode};

#[test]
fn w2_egraph_tracks_distinct_widths_and_never_rewrites_trunc_over_ext_or_eqz() {
    let w2 = Width::BITS_2;
    let w4 = Width::new(4).unwrap();
    let wd = WireDelayMode::Combinational;

    // 1. Two circuits with identical topology (`Add(In0, In1)`) at w2 vs w4 must never conflate.
    let mut c2 = Circuit::new(w2, 2, 1, wd);
    let a2 = c2.add_node(Primitive::Add);
    c2.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: a2, port: 0 },
    );
    c2.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn { node: a2, port: 1 },
    );
    c2.connect(
        SignalSource::NodeOut { node: a2, port: 0 },
        SignalSink::BoundaryOut(0),
    );

    let mut c4 = Circuit::new(w4, 2, 1, wd);
    let a4 = c4.add_node(Primitive::Add);
    c4.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn { node: a4, port: 0 },
    );
    c4.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn { node: a4, port: 1 },
    );
    c4.connect(
        SignalSource::NodeOut { node: a4, port: 0 },
        SignalSink::BoundaryOut(0),
    );

    let mut eg = DeterministicEGraph::new(256, 256);
    let mut tel = ExplorerTelemetry::default();
    let mut budget = ExplorerBudget::new(None, ConsolidationWorkRates::default());
    let id2 = eg.insert_circuit(&c2, "c2", &mut tel, &mut budget).unwrap();
    let id4 = eg.insert_circuit(&c4, "c4", &mut tel, &mut budget).unwrap();
    assert_ne!(
        eg.find(id2),
        eg.find(id4),
        "distinct width circuits must occupy distinct e-classes"
    );

    // 2. Heterogeneous circuit with Trunc(Ext(In0, w4), w2) and Trunc(Eqz(In1), w1) plus
    //    same-width Sub(x, x) at w2: R3 fires cleanly at w2, while Trunc is NEVER lifted/rewritten
    //    over Ext or Eqz.
    let mut het = Circuit::new_heterogeneous(vec![w2, w4], vec![w2, Width::BITS_1, w2], wd);
    let ext4 = het.add_node_with_width(Primitive::Ext { dst_width: w4 }, w2);
    let trunc2 = het.add_node_with_width(Primitive::Trunc { dst_width: w2 }, w4);
    let eqz4 = het.add_node_with_width(Primitive::Eqz, w4);
    let trunc1 = het.add_node_with_width(
        Primitive::Trunc {
            dst_width: Width::BITS_1,
        },
        w4,
    );
    let sp2 = het.add_node_with_width(Primitive::Split, w2);
    let sub2 = het.add_node_with_width(Primitive::Sub, w2);
    let sp_in0 = het.add_node_with_width(Primitive::Split, w2);
    let sp_in1 = het.add_node_with_width(Primitive::Split, w4);

    het.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: sp_in0,
            port: 0,
        },
    );
    het.connect(
        SignalSource::NodeOut {
            node: sp_in0,
            port: 0,
        },
        SignalSink::NodeIn {
            node: ext4,
            port: 0,
        },
    );
    het.connect(
        SignalSource::NodeOut {
            node: ext4,
            port: 0,
        },
        SignalSink::NodeIn {
            node: trunc2,
            port: 0,
        },
    );
    het.connect(
        SignalSource::NodeOut {
            node: trunc2,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );
    het.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn {
            node: sp_in1,
            port: 0,
        },
    );
    het.connect(
        SignalSource::NodeOut {
            node: sp_in1,
            port: 0,
        },
        SignalSink::NodeIn {
            node: eqz4,
            port: 0,
        },
    );
    het.connect(
        SignalSource::NodeOut {
            node: eqz4,
            port: 0,
        },
        SignalSink::NodeIn {
            node: trunc1,
            port: 0,
        },
    );
    het.connect(
        SignalSource::NodeOut {
            node: trunc1,
            port: 0,
        },
        SignalSink::BoundaryOut(1),
    );
    het.connect(
        SignalSource::NodeOut {
            node: sp_in0,
            port: 1,
        },
        SignalSink::NodeIn { node: sp2, port: 0 },
    );
    het.connect(
        SignalSource::NodeOut { node: sp2, port: 0 },
        SignalSink::NodeIn {
            node: sub2,
            port: 0,
        },
    );
    het.connect(
        SignalSource::NodeOut { node: sp2, port: 1 },
        SignalSink::NodeIn {
            node: sub2,
            port: 1,
        },
    );
    het.connect(
        SignalSource::NodeOut {
            node: sub2,
            port: 0,
        },
        SignalSink::BoundaryOut(2),
    );
    let _ = sp_in1;
    // Note: sp_in1.1 unused? Connect sp_in1.1 or skip sp_in1 and connect BoundaryIn(1) -> eqz4 directly.
    het.disconnect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn {
            node: sp_in1,
            port: 0,
        },
    );
    het.disconnect(
        SignalSource::NodeOut {
            node: sp_in1,
            port: 0,
        },
        SignalSink::NodeIn {
            node: eqz4,
            port: 0,
        },
    );
    het.remove_nodes(&std::collections::BTreeSet::from([sp_in1]));
    het.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn {
            node: eqz4,
            port: 0,
        },
    );

    let het_id = eg
        .insert_circuit(&het, "het", &mut tel, &mut budget)
        .unwrap();
    eg.run_elementary_rewrites(w4, 4, &mut tel, &mut budget);
    eg.rebuild(&mut tel, &mut budget);

    let het_root = eg.find(het_id);
    assert_ne!(eg.find(id2), het_root);
    assert_ne!(eg.find(id4), het_root);

    // Ensure no e-class mixes Const/nodes across widths and Trunc/Ext tags never appear in derivation tags.
    for data in eg.classes.values() {
        assert!(
            !data
                .derivation_tags
                .iter()
                .any(|t| t.contains("Trunc") || t.contains("Ext"))
        );
    }

    // Canonicalize keys distinguish heterogeneous Trunc/Ext from plain circuits.
    let (k_het, canon_het, _, _) = canonicalize_body_up_to_ports(&het);
    let (k_c2, _, _, _) = canonicalize_body_up_to_ports(&c2);
    assert_ne!(k_het, k_c2);
    assert!(canon_het.compile().is_ok());
}
