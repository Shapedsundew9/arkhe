//! The guard verdict against `diagnose_residual_with_band`, on pools built to sit near the
//! match-gain threshold, with repeated columns.

use super::*;
use crate::rng::{SeedBank, StreamDomain};
use rand::Rng;
use rand_chacha::ChaCha8Rng;

fn column(rng: &mut ChaCha8Rng, width: Width, residuals: &[u64], g: usize) -> Vec<u64> {
    let len = residuals.len();
    match rng.next_u64() % 4 {
        0 => (0..len).map(|_| width.normalize(rng.next_u64())).collect(),
        1 => vec![width.normalize(rng.next_u64()); len],
        _ => {
            // The residual, shifted, then spoiled until about `g` matches are left to gain.
            let shift = width.normalize(rng.next_u64() % 2);
            let keep = g + rng.next_u64() as usize % (2 * g + 2);
            residuals
                .iter()
                .map(|&r| {
                    if (rng.next_u64() as usize % len) < keep * 2 {
                        width.add(r, shift)
                    } else {
                        width.normalize(rng.next_u64())
                    }
                })
                .collect()
        }
    }
}

#[test]
fn guard_verdict_matches_the_diagnosis_on_every_band() {
    let bands = [(1u8, 3u8), (4, 6), (7, 12)];
    let mut seen = [0u32; 2];
    for case in 0..1200u64 {
        let mut rng = SeedBank::new(case).stream(StreamDomain::GeneratorInit);
        let width = Width::new([1, 2, 3, 4, 8, 16][rng.next_u64() as usize % 6]).unwrap();
        let config = GrowthConfig {
            residual_feedback_mode: if rng.next_u64().is_multiple_of(4) {
                ResidualFeedbackMode::BinaryMatchMismatch
            } else {
                ResidualFeedbackMode::Graded
            },
            ..GrowthConfig::default()
        };
        let len = 8 + rng.next_u64() as usize % 90;
        let rate = [0, 4, 30, 70, 100][rng.next_u64() as usize % 5];
        let residuals: Vec<u64> = (0..len)
            .map(|_| {
                if rng.next_u64() % 100 < rate {
                    width.normalize(rng.next_u64())
                } else {
                    0
                }
            })
            .collect();
        let g = derived_min_match_gain(width, len);
        let mut features: Vec<ResidualFeature> = Vec::new();
        for (tau, lagged) in (0..=12u8).map(|t| (t, t > 0)) {
            for source in 0..2u16 {
                if rng.next_u64().is_multiple_of(3) {
                    continue;
                }
                let name = if !lagged {
                    SourceFeature::BoundaryIn(source)
                } else if source == 0 {
                    SourceFeature::LagIn { channel: 0, tau }
                } else {
                    SourceFeature::LagRes { port: 0, tau }
                };
                let values = if !features.is_empty() && rng.next_u64().is_multiple_of(3) {
                    features[rng.next_u64() as usize % features.len()]
                        .values
                        .clone()
                } else {
                    column(&mut rng, width, &residuals, g)
                };
                features.push(ResidualFeature {
                    name: name.name(),
                    values,
                });
            }
        }
        for first in 0..bands.len() {
            // Each prefix of the bands, so that a later band is not hidden by an earlier one.
            let used = &bands[..=first];
            let expected = used.iter().any(|&(min_tau, max_tau)| {
                let pool: Vec<ResidualFeature> = features
                    .iter()
                    .filter(|f| feature_lag(f) <= max_tau)
                    .cloned()
                    .collect();
                diagnose_residual_with_band(width, &residuals, &pool, config, min_tau, max_tau, 0)
                    .unwrap()
                    .growth_criterion_met
            });
            let buffer = DiagnosticBuffer::new(len);
            for round in 0..2 {
                let met =
                    buffer.growth_criterion_in_any_band(width, &residuals, config, used, 0, |_| {
                        features.clone()
                    });
                assert_eq!(met, expected, "case {case} bands {first} round {round}");
            }
            seen[usize::from(expected)] += 1;
        }
    }
    assert!(seen[0] > 100 && seen[1] > 100, "verdicts seen: {seen:?}");
}
