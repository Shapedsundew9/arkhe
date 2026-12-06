use arkhe::harness::t4_tasks::SourcePromotionTelemetry;
use arkhe::structural::ConsolidationTelemetry;

#[test]
fn source_promotion_observation_serializes_without_inventing_missing_gain() {
    let observation = SourcePromotionTelemetry {
        consolidation: ConsolidationTelemetry::default(),
        committed_net_mdl_gain_bits: None,
    };
    let encoded = serde_json::to_string(&observation).unwrap();
    let decoded: SourcePromotionTelemetry = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded.committed_net_mdl_gain_bits, None);
    assert_eq!(decoded.consolidation.promotion_evaluations, 0);
}
