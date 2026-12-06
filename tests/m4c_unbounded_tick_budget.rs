use arkhe::harness::study::{StudyArgs, active_overrides, m4c_unbounded_tick_budget};

#[test]
fn production_m4c_factory_remains_unbounded_under_actual_study_scales() {
    for factor in [1, 2] {
        let args = StudyArgs {
            study_budget_scale: Some(factor),
            ..StudyArgs::default()
        };
        let session = args
            .begin("m4c_unbounded_tick_budget_no_seed_test", 0, 0, false)
            .expect("zero-length metadata range is study-valid");

        assert_eq!(
            active_overrides()
                .expect("study override is active")
                .budget_scale,
            Some(factor)
        );
        let mut budget = m4c_unbounded_tick_budget();
        assert_eq!(budget.remaining(), u64::MAX);
        assert_eq!(budget.consumed(), 0);
        assert!(budget.try_consume(u64::MAX));
        assert_eq!(budget.remaining(), 0);
        assert_eq!(budget.consumed(), u64::MAX);

        drop(session);
        assert_eq!(active_overrides(), None);
    }
}
