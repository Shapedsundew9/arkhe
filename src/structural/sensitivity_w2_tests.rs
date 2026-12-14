use super::sensitivity_tree::{comb_op_output_base, eval_comb_op};
use super::*;
use crate::rng::SeedBank;
use crate::substrate::{SignalSink, SignalSource, WireDelayMode};

#[test]
fn w2_mixed_width_sensitivity_matches_brute_force_with_zero_drift() {
    let (w2, w8) = (Width::BITS_2, Width::new(8).unwrap());
    let mut c =
        Circuit::new_heterogeneous(vec![w2, w8], vec![w2, w8], WireDelayMode::Combinational);
    let sp2 = c.add_node_with_width(Primitive::Split, w2);
    let d2 = c.add_node_with_width(Primitive::Delay { init: 1 }, w2);
    let ext8 = c.add_node_with_width(Primitive::Ext { dst_width: w8 }, w2);
    let mul8 = c.add_node_with_width(Primitive::Mul, w8);
    let sp8 = c.add_node_with_width(Primitive::Split, w8);
    let d8 = c.add_node_with_width(Primitive::Delay { init: 3 }, w8);
    let trunc2 = c.add_node_with_width(Primitive::Trunc { dst_width: w2 }, w8);
    let add2 = c.add_node_with_width(Primitive::Add, w2);
    let sp_comp = c.add_node_with_width(Primitive::Split, w2);
    let sub_comp = c.add_node_with_width(Primitive::Sub, w2);
    let eqz_comp = c.add_node_with_width(Primitive::Eqz, w2);
    let sp_d2 = c.add_node_with_width(Primitive::Split, w2);

    for (src, dst) in [
        (
            SignalSource::BoundaryIn(0),
            SignalSink::NodeIn { node: sp2, port: 0 },
        ),
        (
            SignalSource::NodeOut { node: sp2, port: 0 },
            SignalSink::NodeIn { node: d2, port: 0 },
        ),
        (
            SignalSource::NodeOut { node: sp2, port: 1 },
            SignalSink::NodeIn {
                node: ext8,
                port: 0,
            },
        ),
        (
            SignalSource::NodeOut {
                node: ext8,
                port: 0,
            },
            SignalSink::NodeIn {
                node: mul8,
                port: 0,
            },
        ),
        (
            SignalSource::BoundaryIn(1),
            SignalSink::NodeIn {
                node: mul8,
                port: 1,
            },
        ),
        (
            SignalSource::NodeOut {
                node: mul8,
                port: 0,
            },
            SignalSink::NodeIn { node: sp8, port: 0 },
        ),
        (
            SignalSource::NodeOut { node: sp8, port: 0 },
            SignalSink::NodeIn { node: d8, port: 0 },
        ),
        (
            SignalSource::NodeOut { node: sp8, port: 1 },
            SignalSink::NodeIn {
                node: trunc2,
                port: 0,
            },
        ),
        (
            SignalSource::NodeOut { node: d2, port: 0 },
            SignalSink::NodeIn {
                node: sp_d2,
                port: 0,
            },
        ),
        (
            SignalSource::NodeOut {
                node: sp_d2,
                port: 0,
            },
            SignalSink::NodeIn {
                node: add2,
                port: 0,
            },
        ),
        (
            SignalSource::NodeOut {
                node: trunc2,
                port: 0,
            },
            SignalSink::NodeIn {
                node: sp_comp,
                port: 0,
            },
        ),
        (
            SignalSource::NodeOut {
                node: sp_comp,
                port: 0,
            },
            SignalSink::NodeIn {
                node: add2,
                port: 1,
            },
        ),
        (
            SignalSource::NodeOut {
                node: sp_d2,
                port: 1,
            },
            SignalSink::NodeIn {
                node: sub_comp,
                port: 0,
            },
        ),
        (
            SignalSource::NodeOut {
                node: sp_comp,
                port: 1,
            },
            SignalSink::NodeIn {
                node: sub_comp,
                port: 1,
            },
        ),
        (
            SignalSource::NodeOut {
                node: sub_comp,
                port: 0,
            },
            SignalSink::NodeIn {
                node: eqz_comp,
                port: 0,
            },
        ),
        (
            SignalSource::NodeOut {
                node: add2,
                port: 0,
            },
            SignalSink::BoundaryOut(0),
        ),
        (
            SignalSource::NodeOut { node: d8, port: 0 },
            SignalSink::BoundaryOut(1),
        ),
    ] {
        c.connect(src, dst);
    }

    let compiled = c.compile().unwrap();
    let mut state = ScalarState::new(&compiled);
    state.step(&compiled, &[2, 6], &mut [0; 2]).unwrap();
    let target = ComparatorTarget {
        sub_node: sub_comp,
        eqz_node: eqz_comp,
    };

    let mut audited_evals = 0u64;
    let snap = counterfactual_sensitivity_with_comparators_audited(
        &c,
        &compiled,
        &state,
        SeedBank::new(17),
        0,
        16,
        &[target],
        &mut audited_evals,
    )
    .unwrap();
    assert_eq!(
        audited_evals,
        exact_wake_sensitivity_node_evals(&c, &compiled, 16, &[target])
    );

    let base_wires = state.wire_values();
    let ops = compiled.comb_ops();
    let out_drivers = compiled.output_drivers();
    let mut latch_sources = vec![None; compiled.total_registers()];
    for &(r, w) in compiled.delay_latches() {
        latch_sources[r] = Some(w);
    }
    let mut node_out_base = Vec::with_capacity(c.node_count());
    let mut next_w = usize::from(compiled.num_inputs());
    for prim in c.nodes() {
        node_out_base.push(next_w);
        next_w += usize::from(prim.output_arity());
    }
    let sub_wire = node_out_base[sub_comp.index()];
    let eqz_wire = node_out_base[eqz_comp.index()];
    let mut work = vec![0u64; base_wires.len()];
    for (n_idx, prim) in c.nodes().iter().enumerate() {
        let base_w = node_out_base[n_idx];
        let arity = usize::from(prim.output_arity());
        let nw = compiled.wire_widths()[base_w];
        let card = 1u64 << nw.bits();
        let actual = base_wires[base_w];
        let mut out_changes = vec![0usize; out_drivers.len()];
        let mut latch_changes = vec![0usize; latch_sources.len()];
        let mut sub_changes = 0usize;
        let mut eqz_changes = 0usize;
        for alt in 0..card {
            if alt == actual {
                continue;
            }
            work.copy_from_slice(base_wires);
            for slot in 0..arity {
                work[base_w + slot] = alt;
            }
            for &op in ops {
                if comb_op_output_base(op) == base_w {
                    continue;
                }
                eval_comb_op(op, &mut work);
            }
            for (p, &drv_opt) in out_drivers.iter().enumerate() {
                if let Some(drv) = drv_opt
                    && work[drv] != base_wires[drv]
                {
                    out_changes[p] += 1;
                }
            }
            for (r, &src_opt) in latch_sources.iter().enumerate() {
                if let Some(src) = src_opt
                    && work[src] != base_wires[src]
                {
                    latch_changes[r] += 1;
                }
            }
            if work[sub_wire] != base_wires[sub_wire] {
                sub_changes += 1;
            }
            if work[eqz_wire] != base_wires[eqz_wire] {
                eqz_changes += 1;
            }
        }
        let denom = (card - 1) as f64;
        for (p, &cnt) in out_changes.iter().enumerate() {
            assert_eq!(snap.base.output_by_node[n_idx][p], (cnt as f64) / denom);
        }
        for (r, &cnt) in latch_changes.iter().enumerate() {
            assert_eq!(snap.base.latch_by_node[n_idx][r], (cnt as f64) / denom);
        }
        assert_eq!(
            snap.comparator_sub_by_node[n_idx][0],
            (sub_changes as f64) / denom
        );
        assert_eq!(
            snap.comparator_eqz_by_node[n_idx][0],
            (eqz_changes as f64) / denom
        );
    }
}
