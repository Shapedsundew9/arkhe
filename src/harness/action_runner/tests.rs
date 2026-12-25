use super::*;
use crate::harness::action_tasks::M6Regime;
use crate::substrate::Width;

const HORIZON: u64 = 2_000;

#[test]
fn a_corroboration_gets_the_tick_of_its_verdict() {
    let spec = ActionTaskSpec {
        kind: M6TaskKind::TrueCausalChain,
        width: Width::new(1).unwrap(),
        regime: M6Regime::Clean,
    };
    let arm = run_active_unit(spec, 0, HORIZON).unwrap().guided;
    assert!(!arm.corroborations.is_empty());
    let total: u64 = arm.judgements.iter().map(|j| j.2).sum();
    assert_eq!(arm.corroborations.len() as u64, total);
    assert!(
        arm.corroborations
            .iter()
            .all(|c| c.1 < arm.record.wake_ticks)
    );
}

/// DR #70.21(7): the census audit only reads the learner.
#[test]
fn an_active_record_with_the_audit_equals_one_without() {
    let spec = ActionTaskSpec {
        kind: M6TaskKind::SpuriousFork,
        width: Width::new(1).unwrap(),
        regime: M6Regime::Clean,
    };
    let unit = run_active_unit(spec, 0, HORIZON).unwrap();
    let mut wake = EpisodeState::new(spec, 0, SleepSchedule::None, HORIZON, None).unwrap();
    wake.run(RunUntil::End, |_| ActionFrame::Passive);
    let cap = Some(wake.learner.compute_ledger().total_node_evals());
    let arms = [
        (&unit.guided, ActionMode::EpistemicGuided, None),
        (
            &unit.random,
            ActionMode::RandomExploratory,
            Some(unit.guided.interventional_ticks),
        ),
    ];
    for arm in [&unit.guided, &unit.random] {
        assert_eq!(arm.self_intervened_reward_abs_max, 0.0);
        assert_eq!(arm.action_port_scored_max, 0);
        for &(port, _, corroborated) in &arm.judgements {
            let ticks = arm.corroborations.iter().filter(|c| c.0 == port);
            assert_eq!(ticks.count() as u64, corroborated);
        }
        for cone in &arm.refuted_cones {
            let tested = arm.min_tested_hypothesis_bits.iter();
            let (_, least) = tested.clone().find(|b| b.0 == cone.port).unwrap();
            assert!(cone.hypothesis_bits >= *least);
        }
    }
    for (audited, mode, budget) in arms {
        let schedule = SleepSchedule::ConsistencyOnly;
        let mut arm = EpisodeState::new(spec, 0, schedule, HORIZON, cap).unwrap();
        arm.set_action_mode(mode);
        if let Some(budget) = budget {
            arm.learner.set_action_budget(budget);
        }
        arm.action_eval_cap = Some(unit.twin.total_node_evals);
        arm.learner.enable_epistemic_audit();
        run_audited(&mut arm, None);

        let label = audited.record.arm.as_str();
        assert!(!audited.refutations.is_empty(), "{label}");
        let mut record = audited.record.clone();
        record.wall_seconds = 0.0;
        assert_eq!(record, arm.finalize(label, 0.0));
        let refutations: Vec<_> = arm
            .learner
            .refutations()
            .iter()
            .map(|r| (r.port, r.tick))
            .collect();
        assert_eq!(audited.refutations, refutations, "{label}");
        assert_eq!(audited.substrate_ticks, arm.elapsed_ticks(), "{label}");
        assert_eq!(audited.first_action_tick, arm.first_action_tick, "{label}");
        assert_eq!(audited.interventional_ticks, arm.interventional_ticks);
        assert_eq!(
            [
                audited.counterexamples_stored,
                audited.counterexample_rejections,
                audited.counterexample_buffer_evictions,
            ],
            arm.learner.counterexample_counters(),
            "{label}"
        );
        assert_eq!(audited.removal_gate, arm.learner.removal_gate_counts());
    }
}
