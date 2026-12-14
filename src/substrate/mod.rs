//! Charter §2 Substrate: exact $\mathbb{Z}_{2^k}$ values, Level-0 primitives, invariants, and evaluators.

pub mod circuit;
pub mod eval;
pub mod invariants;
pub mod primitive;
pub mod value;

pub use circuit::{Circuit, Edge, NodeId, SignalSink, SignalSource, WireDelayMode};
pub use eval::{BitParallel64State, CompiledCircuit, EvalError, ScalarState};
pub use invariants::InvariantError;
pub use primitive::Primitive;
pub use value::{Width, WidthError};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invariant_rejections_cover_all_charter_2_5_rules() {
        // 1. Combinational loop without DELAY is rejected.
        let mut loop_circ = Circuit::new(Width::BITS_1, 0, 0, WireDelayMode::Combinational);
        let n0 = loop_circ.add_node(Primitive::Eqz);
        let n1 = loop_circ.add_node(Primitive::Eqz);
        loop_circ.connect(
            SignalSource::NodeOut { node: n0, port: 0 },
            SignalSink::NodeIn { node: n1, port: 0 },
        );
        loop_circ.connect(
            SignalSource::NodeOut { node: n1, port: 0 },
            SignalSink::NodeIn { node: n0, port: 0 },
        );
        assert!(matches!(
            loop_circ.compile(),
            Err(InvariantError::CombinationalLoop { .. })
        ));

        // 2. Adding a DELAY inside the cycle makes it valid!
        let mut osc = Circuit::new(Width::BITS_1, 0, 1, WireDelayMode::Combinational);
        let d = osc.add_node(Primitive::delay_zero());
        let s = osc.add_node(Primitive::Split);
        let inv = osc.add_node(Primitive::Eqz);
        osc.connect(
            SignalSource::NodeOut { node: d, port: 0 },
            SignalSink::NodeIn { node: s, port: 0 },
        );
        osc.connect(
            SignalSource::NodeOut { node: s, port: 0 },
            SignalSink::NodeIn { node: inv, port: 0 },
        );
        osc.connect(
            SignalSource::NodeOut { node: inv, port: 0 },
            SignalSink::NodeIn { node: d, port: 0 },
        );
        osc.connect(
            SignalSource::NodeOut { node: s, port: 1 },
            SignalSink::BoundaryOut(0),
        );
        let compiled = osc.compile().expect("DELAY breaks cycle");
        let mut st = ScalarState::new(&compiled);
        let mut out = [0u64];
        let mut trace = Vec::new();
        for _ in 0..6 {
            st.step(&compiled, &[], &mut out).unwrap();
            trace.push(out[0]);
        }
        assert_eq!(trace, vec![0, 1, 0, 1, 0, 1]);

        // 3. Fan-out without SPLIT is rejected.
        let mut bad_fan = Circuit::new(Width::BITS_2, 1, 2, WireDelayMode::Combinational);
        bad_fan.connect(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0));
        bad_fan.connect(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(1));
        assert!(matches!(
            bad_fan.compile(),
            Err(InvariantError::IllegalFanOut { .. })
        ));

        // 4. Multiple drivers to one boundary output port is rejected.
        let mut bad_drv = Circuit::new(Width::BITS_2, 2, 1, WireDelayMode::Combinational);
        bad_drv.connect(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0));
        bad_drv.connect(SignalSource::BoundaryIn(1), SignalSink::BoundaryOut(0));
        assert!(matches!(
            bad_drv.compile(),
            Err(InvariantError::MultipleDrivers { .. })
        ));

        // 5. Unconnected active primitive input is rejected.
        let mut unconn = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::Combinational);
        let add = unconn.add_node(Primitive::Add);
        unconn.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: add, port: 0 },
        );
        unconn.connect(
            SignalSource::NodeOut { node: add, port: 0 },
            SignalSink::BoundaryOut(0),
        );
        assert!(matches!(
            unconn.compile(),
            Err(InvariantError::UnconnectedInput { node, port: 1 }) if node == add
        ));

        // 6. Zero hops in TicksPerHop mode is rejected; >=1 hops breaks loops cleanly.
        let mut zero_hop = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::TicksPerHop);
        zero_hop.connect_hops(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0), 0);
        assert!(matches!(
            zero_hop.compile(),
            Err(InvariantError::ZeroHopInDelayedMode { edge_index: 0 })
        ));
    }

    #[test]
    fn ticks_per_hop_pipeline_matches_exact_hop_latency() {
        let mut pipe = Circuit::new(Width::BITS_2, 1, 1, WireDelayMode::TicksPerHop);
        pipe.connect_hops(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0), 3);
        let compiled = pipe.compile().unwrap();
        let mut st = ScalarState::new(&compiled);
        let mut out = [0u64];
        let inputs = [1u64, 2, 3, 1, 0, 2];
        let mut outputs = Vec::new();
        for &x in &inputs {
            st.step(&compiled, &[x], &mut out).unwrap();
            outputs.push(out[0]);
        }
        assert_eq!(outputs, vec![0, 0, 0, 1, 2, 3]);
    }

    #[test]
    fn w2_strict_edge_width_typing_and_conversion_invariants() {
        let w2 = Width::BITS_2;
        let w4 = Width::new(4).unwrap();
        let w8 = Width::new(8).unwrap();

        // 1. Direct edge width mismatch rejected.
        let mut mismatch =
            Circuit::new_heterogeneous(vec![w2], vec![w4], WireDelayMode::Combinational);
        mismatch.connect(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0));
        assert!(matches!(
            mismatch.compile(),
            Err(InvariantError::WidthMismatch {
                edge_index: 0,
                src_width,
                dst_width,
            }) if src_width == w2 && dst_width == w4
        ));

        // 2. Invalid Trunc direction (dst >= src) rejected.
        for bad_dst in [w4, w8] {
            let mut bad_trunc =
                Circuit::new_heterogeneous(vec![w4], vec![bad_dst], WireDelayMode::Combinational);
            let t = bad_trunc.add_node_with_width(Primitive::Trunc { dst_width: bad_dst }, w4);
            bad_trunc.connect(
                SignalSource::BoundaryIn(0),
                SignalSink::NodeIn { node: t, port: 0 },
            );
            bad_trunc.connect(
                SignalSource::NodeOut { node: t, port: 0 },
                SignalSink::BoundaryOut(0),
            );
            assert!(matches!(
                bad_trunc.compile(),
                Err(InvariantError::InvalidConversionDirection {
                    node,
                    src_width,
                    dst_width,
                    ..
                }) if node == t && src_width == w4 && dst_width == bad_dst
            ));
        }

        // 3. Invalid Ext direction (dst <= src) rejected.
        for bad_dst in [Width::BITS_1, w2] {
            let mut bad_ext =
                Circuit::new_heterogeneous(vec![w2], vec![bad_dst], WireDelayMode::Combinational);
            let e = bad_ext.add_node_with_width(Primitive::Ext { dst_width: bad_dst }, w2);
            bad_ext.connect(
                SignalSource::BoundaryIn(0),
                SignalSink::NodeIn { node: e, port: 0 },
            );
            bad_ext.connect(
                SignalSource::NodeOut { node: e, port: 0 },
                SignalSink::BoundaryOut(0),
            );
            assert!(matches!(
                bad_ext.compile(),
                Err(InvariantError::InvalidConversionDirection {
                    node,
                    src_width,
                    dst_width,
                    ..
                }) if node == e && src_width == w2 && dst_width == bad_dst
            ));
        }

        // 4. Unmasked Delay init (crafted via serde) rejected at node width.
        let tampered_json = r#"{
            "width": 4,
            "num_inputs": 1,
            "num_outputs": 1,
            "wire_delay": "Combinational",
            "nodes": [{"Delay": {"init": 5}}],
            "edges": [
                {"src": {"BoundaryIn": 0}, "dst": {"NodeIn": {"node": 0, "port": 0}}, "hops": 0},
                {"src": {"NodeOut": {"node": 0, "port": 0}}, "dst": {"BoundaryOut": 0}, "hops": 0}
            ],
            "input_widths": [2],
            "output_widths": [2],
            "node_widths": [2]
        }"#;
        let tampered: Circuit = serde_json::from_str(tampered_json).unwrap();
        assert!(matches!(
            tampered.compile(),
            Err(InvariantError::UnmaskedDelayInit {
                init: 5,
                width,
                ..
            }) if width == w2
        ));

        // 5. Legacy JSON without width metadata deserializes identically to Circuit::new.
        let legacy_json = r#"{
            "width": 2,
            "num_inputs": 1,
            "num_outputs": 1,
            "wire_delay": "Combinational",
            "nodes": [],
            "edges": [{"src": {"BoundaryIn": 0}, "dst": {"BoundaryOut": 0}, "hops": 0}]
        }"#;
        let legacy: Circuit = serde_json::from_str(legacy_json).unwrap();
        assert!(!legacy.is_heterogeneous());
        assert_eq!(legacy.input_width(0), w2);
        assert_eq!(legacy.output_width(0), w2);
    }

    #[test]
    fn w2_scalar_state_mixed_width_eval_and_bitparallel_rejection() {
        let w1 = Width::BITS_1;
        let w2 = Width::BITS_2;
        let w4 = Width::new(4).unwrap();
        let w8 = Width::new(8).unwrap();

        // Build mixed-width circuit:
        // In(0): w1, In(1): w2, In(2): w8
        // Out(0): w2 = Trunc_2(Mul_8(Ext_8(In0) +_8 Ext_8(In1), In2) +_8 Delay_8(init=3))
        // Out(1): w4 = Ext_4(Delay_2(init=2, In1))
        let mut c = Circuit::new_heterogeneous(
            vec![w1, w2, w8],
            vec![w2, w4],
            WireDelayMode::Combinational,
        );
        let ext0 = c.add_node_with_width(Primitive::Ext { dst_width: w8 }, w1);
        let ext1 = c.add_node_with_width(Primitive::Ext { dst_width: w8 }, w2);
        let add8 = c.add_node_with_width(Primitive::Add, w8);
        let mul8 = c.add_node_with_width(Primitive::Mul, w8);
        let d8 = c.add_node_with_width(Primitive::Delay { init: 3 }, w8);
        let add8_d = c.add_node_with_width(Primitive::Add, w8);
        let trunc2 = c.add_node_with_width(Primitive::Trunc { dst_width: w2 }, w8);

        let sp1 = c.add_node_with_width(Primitive::Split, w2);
        let d2 = c.add_node_with_width(Primitive::Delay { init: 2 }, w2);
        let ext4 = c.add_node_with_width(Primitive::Ext { dst_width: w4 }, w2);

        c.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: ext0,
                port: 0,
            },
        );
        c.connect(
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn { node: sp1, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: sp1, port: 0 },
            SignalSink::NodeIn {
                node: ext1,
                port: 0,
            },
        );
        c.connect(
            SignalSource::NodeOut { node: sp1, port: 1 },
            SignalSink::NodeIn { node: d2, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut {
                node: ext0,
                port: 0,
            },
            SignalSink::NodeIn {
                node: add8,
                port: 0,
            },
        );
        c.connect(
            SignalSource::NodeOut {
                node: ext1,
                port: 0,
            },
            SignalSink::NodeIn {
                node: add8,
                port: 1,
            },
        );
        c.connect(
            SignalSource::NodeOut {
                node: add8,
                port: 0,
            },
            SignalSink::NodeIn {
                node: mul8,
                port: 0,
            },
        );
        c.connect(
            SignalSource::BoundaryIn(2),
            SignalSink::NodeIn {
                node: mul8,
                port: 1,
            },
        );
        c.connect(
            SignalSource::NodeOut {
                node: mul8,
                port: 0,
            },
            SignalSink::NodeIn { node: d8, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: d8, port: 0 },
            SignalSink::NodeIn {
                node: add8_d,
                port: 0,
            },
        );
        c.connect(
            SignalSource::BoundaryIn(2),
            SignalSink::NodeIn {
                node: add8_d,
                port: 1,
            },
        );
        // Wait: BoundaryIn(2) cannot drive both mul8 and add8_d without Split; insert Split!
        c.disconnect(
            SignalSource::BoundaryIn(2),
            SignalSink::NodeIn {
                node: mul8,
                port: 1,
            },
        );
        c.disconnect(
            SignalSource::BoundaryIn(2),
            SignalSink::NodeIn {
                node: add8_d,
                port: 1,
            },
        );
        let sp2 = c.add_node_with_width(Primitive::Split, w8);
        c.connect(
            SignalSource::BoundaryIn(2),
            SignalSink::NodeIn { node: sp2, port: 0 },
        );
        c.connect(
            SignalSource::NodeOut { node: sp2, port: 0 },
            SignalSink::NodeIn {
                node: mul8,
                port: 1,
            },
        );
        c.connect(
            SignalSource::NodeOut { node: sp2, port: 1 },
            SignalSink::NodeIn {
                node: add8_d,
                port: 1,
            },
        );
        c.connect(
            SignalSource::NodeOut {
                node: add8_d,
                port: 0,
            },
            SignalSink::NodeIn {
                node: trunc2,
                port: 0,
            },
        );
        c.connect(
            SignalSource::NodeOut {
                node: trunc2,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        );
        c.connect(
            SignalSource::NodeOut { node: d2, port: 0 },
            SignalSink::NodeIn {
                node: ext4,
                port: 0,
            },
        );
        c.connect(
            SignalSource::NodeOut {
                node: ext4,
                port: 0,
            },
            SignalSink::BoundaryOut(1),
        );

        let compiled = c.compile().unwrap();
        assert!(compiled.is_heterogeneous());
        assert!(matches!(
            BitParallel64State::new(&compiled),
            Err(EvalError::UnsupportedBitParallelHeterogeneous)
        ));

        let mut st = ScalarState::new(&compiled);
        let mut out = [0u64; 2];
        let mut ref_d8 = 3u64;
        let mut ref_d2 = 2u64;
        for (x0, x1, x2) in [(3u64, 7u64, 255u64), (1, 2, 17), (0, 3, 200), (5, 1, 9)] {
            st.step(&compiled, &[x0, x1, x2], &mut out).unwrap();
            let in0 = x0 & 1;
            let in1 = x1 & 3;
            let in2 = x2 & 255;
            let exp_out0 = ref_d8.wrapping_add(in2) & 3;
            let exp_out1 = ref_d2;
            assert_eq!(out, [exp_out0, exp_out1]);
            ref_d8 = ((in0 + in1) * in2) & 255;
            ref_d2 = in1;
        }

        // Remove node keeps node_widths synchronized.
        let mut c2 = Circuit::new_heterogeneous(vec![w2], vec![w2], WireDelayMode::Combinational);
        let dead = c2.add_node_with_width(Primitive::Eqz, w8);
        let live = c2.add_node_with_width(Primitive::Eqz, w2);
        c2.connect(
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn {
                node: live,
                port: 0,
            },
        );
        c2.connect(
            SignalSource::NodeOut {
                node: live,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        );
        let mut rem = std::collections::BTreeSet::new();
        rem.insert(dead);
        let map = c2.remove_nodes(&rem);
        let new_live = map[live.index()].unwrap();
        assert_eq!(c2.node_input_width(new_live), w2);
        assert!(c2.compile().is_ok());
    }
}
