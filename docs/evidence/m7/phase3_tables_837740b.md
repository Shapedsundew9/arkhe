# M7a Phase 3c tables, commit 837740b, against Phase 2 (e6e8ac8)

Copied for [the Phase 3 record](phase3_record.md) from the verifier's tables file, `scratchpad/m7/phase3c_tables_837740b.md` (uncommitted, SHA-256 `9cc67de27ae43eeba605be631510ca919ee2c9743ddd0e78e4f480dc17b263a9`). Changed here only:

- The 1,440 new `m6` paths are left out. They are the two twin fields in 720 promotion runs; their maxima are under `G7a.2`.
- 137 binding rows that are zero or missing in both reports are left out.
- **Read the correction at the end first:** the nine `C3` rows marked NO have no twin value, are unchanged, and hold.

## Conservation keys (fields ruling): every differing path
| suite | cell | path | Phase 2 | new | limit | holds | <=1e-11 finite |
|---|---|---|---|---|---|---|---|
| m4c | G4C.1 clean T4:Level2Composite:k1:clean | /gates[0]/stratified/clean/tasks[0]/tail_metrics/g4c1_max_conservation_err | 5.684341886080802e-15 | 3.092281986027956e-14 | 1 | yes | yes |
| m4c | G4C.1 clean T4:RhythmRecombination:k1:clean | /gates[0]/stratified/clean/tasks[2]/tail_metrics/g4c1_max_conservation_err | 1.1368683772161603e-16 | 6.366462912410498e-15 | 1 | yes | yes |
| m4c | G4C.1 clean T4:RhythmRecombination:k2:clean | /gates[0]/stratified/clean/tasks[3]/tail_metrics/g4c1_max_conservation_err | 2.7284841053187848e-15 | 8.185452315956354e-15 | 1 | yes | yes |
| m4c | G4C.1 clean T4:SharedTapLfsr:k1:clean | /gates[0]/stratified/clean/tasks[4]/tail_metrics/g4c1_max_conservation_err | 4.547473508864641e-16 | 3.092281986027956e-14 | 1 | yes | yes |
| m4c | G4C.1 clean T4:SharedTapLfsr:k2:clean | /gates[0]/stratified/clean/tasks[5]/tail_metrics/g4c1_max_conservation_err | 9.094947017729283e-16 | 2.0463630789890884e-15 | 1 | yes | yes |
| m4c | G4C.1 noisy T4:Level2Composite:k1:noisy | /gates[0]/stratified/noisy/tasks[0]/tail_metrics/g4c1_max_conservation_err | 4.85722573273506e-19 | 1.1596057447604834e-14 | 1 | yes | yes |
| m4c | G4C.1 noisy T4:RhythmRecombination:k1:noisy | /gates[0]/stratified/noisy/tasks[2]/tail_metrics/g4c1_max_conservation_err | 1.3877787807814457e-19 | 1.2960299500264228e-14 | 1 | yes | yes |
| m4c | G4C.1 noisy T4:RhythmRecombination:k2:noisy | /gates[0]/stratified/noisy/tasks[3]/tail_metrics/g4c1_max_conservation_err | 8.86757334228605e-15 | 4.7293724492192266e-14 | 1 | yes | yes |
| m4c | G4C.1 noisy T4:SharedTapLfsr:k1:noisy | /gates[0]/stratified/noisy/tasks[4]/tail_metrics/g4c1_max_conservation_err | 1.3877787807814457e-19 | 1.1596057447604834e-14 | 1 | yes | yes |
| m4c | G4C.1 noisy T4:SharedTapLfsr:k2:noisy | /gates[0]/stratified/noisy/tasks[5]/tail_metrics/g4c1_max_conservation_err | 5.4569682106375695e-15 | 7.958078640513123e-15 | 1 | yes | yes |
| m4c | G4C.1 noisy T4:SpatialCA:k1:noisy | /gates[0]/stratified/noisy/tasks[6]/tail_metrics/g4c1_max_conservation_err | 1.3877787807814457e-19 | 1.2505552149377763e-15 | 1 | yes | yes |
| m4c | Clean | /task_summaries[0]/tail_metrics/g4c1_max_conservation_err | 1.1368683772161603e-16 | 6.366462912410498e-15 | 1 | yes | yes |
| m4c | Clean | /task_summaries[1]/tail_metrics/g4c1_max_conservation_err | 4.547473508864641e-16 | 3.092281986027956e-14 | 1 | yes | yes |
| m4c | Clean | /task_summaries[3]/tail_metrics/g4c1_max_conservation_err | 5.684341886080802e-15 | 3.092281986027956e-14 | 1 | yes | yes |
| m4c | Noisy | /task_summaries[5]/tail_metrics/g4c1_max_conservation_err | 1.3877787807814457e-19 | 1.2960299500264228e-14 | 1 | yes | yes |
| m4c | Noisy | /task_summaries[6]/tail_metrics/g4c1_max_conservation_err | 1.3877787807814457e-19 | 1.1596057447604834e-14 | 1 | yes | yes |
| m4c | Noisy | /task_summaries[7]/tail_metrics/g4c1_max_conservation_err | 1.3877787807814457e-19 | 1.2505552149377763e-15 | 1 | yes | yes |
| m4c | Noisy | /task_summaries[8]/tail_metrics/g4c1_max_conservation_err | 4.85722573273506e-19 | 1.1596057447604834e-14 | 1 | yes | yes |
| m4c | Clean | /task_summaries[10]/tail_metrics/g4c1_max_conservation_err | 2.7284841053187848e-15 | 8.185452315956354e-15 | 1 | yes | yes |
| m4c | Clean | /task_summaries[11]/tail_metrics/g4c1_max_conservation_err | 9.094947017729283e-16 | 2.0463630789890884e-15 | 1 | yes | yes |
| m4c | Noisy | /task_summaries[15]/tail_metrics/g4c1_max_conservation_err | 8.86757334228605e-15 | 4.7293724492192266e-14 | 1 | yes | yes |
| m4c | Noisy | /task_summaries[16]/tail_metrics/g4c1_max_conservation_err | 5.4569682106375695e-15 | 7.958078640513123e-15 | 1 | yes | yes |
| m5 | G5.1 clean TRUNC:RhythmRecombination:k4->k1:clean | /gates[0]/stratified/clean/tasks[11]/tail_metrics/g51_max_conservation_err | 1.7053025658242404e-15 | 5.638867150992155e-14 | 1 | yes | yes |
| m5 | G5.1 clean TRUNC:RhythmRecombination:k8->k1:clean | /gates[0]/stratified/clean/tasks[12]/tail_metrics/g51_max_conservation_err | 1.7053025658242404e-15 | 5.820766091346741e-14 | 1 | yes | yes |
| m6 | C1/k1/clean | /gates[0]/cells[0]/tail_metrics/g61_max_conservation_err | 8.640199666842818e-15 | 1.2278178473934531e-14 | 2 | yes | yes |
| m6 | C1/k1/noisy_q0.025 | /gates[0]/cells[2]/tail_metrics/g61_max_conservation_err | 5.4569682106375695e-15 | 7.048583938740194e-15 | 2 | yes | yes |
| m6 | C1/k2/clean | /gates[0]/cells[3]/tail_metrics/g61_max_conservation_err | 1.546140993013978e-14 | 3.2741809263825414e-14 | 2 | yes | yes |
| m6 | C1/k2/noisy_q0.01 | /gates[0]/cells[4]/tail_metrics/g61_max_conservation_err | 1.682565198279917e-14 | 1.9099388737231494e-14 | 2 | yes | yes |
| m6 | C1/k4/clean | /gates[0]/cells[6]/tail_metrics/g61_max_conservation_err | 1.9099388737231494e-14 | 2.091837814077735e-14 | 2 | yes | yes |
| m6 | C2/k2/noisy_q0.01 | /gates[0]/cells[13]/tail_metrics/g61_max_conservation_err | 2.2737367544323207e-14 | 3.183231456205249e-14 | 2 | yes | yes |
| m6 | C2/k2/noisy_q0.025 | /gates[0]/cells[14]/tail_metrics/g61_max_conservation_err | 2.000888343900442e-14 | 2.7284841053187846e-14 | 2 | yes | yes |
| m6 | C2/k4/clean | /gates[0]/cells[15]/tail_metrics/g61_max_conservation_err | 2.637534635141492e-14 | 6.184563972055912e-14 | 2 | yes | yes |
| m6 | C2/k4/noisy_q0.025 | /gates[0]/cells[17]/tail_metrics/g61_max_conservation_err | 4.7293724492192266e-14 | 5.820766091346741e-14 | 2 | yes | yes |

## m6 limit 2 over all g61 cells
| path | cell | Phase 2 | new | twin max | holds |
|---|---|---|---|---|---|
| /gates[0]/cells[0]/tail_metrics/g61_max_conservation_err | C1/k1/clean | 8.640199666842818e-15 | 1.2278178473934531e-14 | 1.2278178473934531e-14 | yes |
| /gates[0]/cells[1]/tail_metrics/g61_max_conservation_err | C1/k1/noisy_q0.01 | 1.1368683772161604e-14 | 1.1368683772161604e-14 | 1.0913936421275139e-14 | yes |
| /gates[0]/cells[2]/tail_metrics/g61_max_conservation_err | C1/k1/noisy_q0.025 | 5.4569682106375695e-15 | 7.048583938740194e-15 | 7.048583938740194e-15 | yes |
| /gates[0]/cells[3]/tail_metrics/g61_max_conservation_err | C1/k2/clean | 1.546140993013978e-14 | 3.2741809263825414e-14 | 3.2741809263825414e-14 | yes |
| /gates[0]/cells[4]/tail_metrics/g61_max_conservation_err | C1/k2/noisy_q0.01 | 1.682565198279917e-14 | 1.9099388737231494e-14 | 1.9099388737231494e-14 | yes |
| /gates[0]/cells[5]/tail_metrics/g61_max_conservation_err | C1/k2/noisy_q0.025 | 1.9554136088117956e-14 | 1.9554136088117956e-14 | 1.4097167877480388e-14 | yes |
| /gates[0]/cells[6]/tail_metrics/g61_max_conservation_err | C1/k4/clean | 1.9099388737231494e-14 | 2.091837814077735e-14 | 2.091837814077735e-14 | yes |
| /gates[0]/cells[7]/tail_metrics/g61_max_conservation_err | C1/k4/noisy_q0.01 | 2.546585164964199e-14 | 2.546585164964199e-14 | 2.000888343900442e-14 | yes |
| /gates[0]/cells[8]/tail_metrics/g61_max_conservation_err | C1/k4/noisy_q0.025 | 2.1827872842550278e-14 | 2.1827872842550278e-14 | 1.4551915228366852e-14 | yes |
| /gates[0]/cells[9]/tail_metrics/g61_max_conservation_err | C2/k1/clean | 1.1823431123048067e-14 | 1.1823431123048067e-14 | 8.185452315956354e-15 | yes |
| /gates[0]/cells[10]/tail_metrics/g61_max_conservation_err | C2/k1/noisy_q0.01 | 2.1827872842550278e-14 | 2.1827872842550278e-14 | 1.4097167877480388e-14 | yes |
| /gates[0]/cells[11]/tail_metrics/g61_max_conservation_err | C2/k1/noisy_q0.025 | 1.7280399333685636e-14 | 1.7280399333685636e-14 | 1.2278178473934531e-14 | yes |
| /gates[0]/cells[12]/tail_metrics/g61_max_conservation_err | C2/k2/clean | 1.9099388737231494e-14 | 1.9099388737231494e-14 | 1.1368683772161604e-14 | yes |
| /gates[0]/cells[13]/tail_metrics/g61_max_conservation_err | C2/k2/noisy_q0.01 | 2.2737367544323207e-14 | 3.183231456205249e-14 | 3.183231456205249e-14 | yes |
| /gates[0]/cells[14]/tail_metrics/g61_max_conservation_err | C2/k2/noisy_q0.025 | 2.000888343900442e-14 | 2.7284841053187846e-14 | 2.7284841053187846e-14 | yes |
| /gates[0]/cells[15]/tail_metrics/g61_max_conservation_err | C2/k4/clean | 2.637534635141492e-14 | 6.184563972055912e-14 | 6.184563972055912e-14 | yes |
| /gates[0]/cells[16]/tail_metrics/g61_max_conservation_err | C2/k4/noisy_q0.01 | 8.003553375601768e-14 | 8.003553375601768e-14 | 8.003553375601768e-14 | yes |
| /gates[0]/cells[17]/tail_metrics/g61_max_conservation_err | C2/k4/noisy_q0.025 | 4.7293724492192266e-14 | 5.820766091346741e-14 | 5.820766091346741e-14 | yes |
| /gates[0]/cells[18]/tail_metrics/g61_max_conservation_err | C3/k1/clean | 1.6370904631912707e-14 | 1.6370904631912707e-14 | None | NO |
| /gates[0]/cells[19]/tail_metrics/g61_max_conservation_err | C3/k1/noisy_q0.01 | 1.2732925824820996e-14 | 1.2732925824820996e-14 | None | NO |
| /gates[0]/cells[20]/tail_metrics/g61_max_conservation_err | C3/k1/noisy_q0.025 | 1.5006662579253317e-14 | 1.5006662579253317e-14 | None | NO |
| /gates[0]/cells[21]/tail_metrics/g61_max_conservation_err | C3/k2/clean | 1.3642420526593923e-14 | 1.3642420526593923e-14 | None | NO |
| /gates[0]/cells[22]/tail_metrics/g61_max_conservation_err | C3/k2/noisy_q0.01 | 3.910827217623591e-14 | 3.910827217623591e-14 | None | NO |
| /gates[0]/cells[23]/tail_metrics/g61_max_conservation_err | C3/k2/noisy_q0.025 | 3.54702933691442e-14 | 3.54702933691442e-14 | None | NO |
| /gates[0]/cells[24]/tail_metrics/g61_max_conservation_err | C3/k4/clean | 6.548361852765083e-14 | 6.548361852765083e-14 | None | NO |
| /gates[0]/cells[25]/tail_metrics/g61_max_conservation_err | C3/k4/noisy_q0.01 | 8.003553375601768e-14 | 8.003553375601768e-14 | None | NO |
| /gates[0]/cells[26]/tail_metrics/g61_max_conservation_err | C3/k4/noisy_q0.025 | 4.7293724492192266e-14 | 4.7293724492192266e-14 | None | NO |

## Difference counts (provenance and time excluded)
| suite | differing paths | of the three keys | other | new paths |
|---|---|---|---|---|
| m2a | 0 | 0 | 0 | 0 |
| m2b | 0 | 0 | 0 | 0 |
| m3 | 0 | 0 | 0 | 0 |
| m4a | 0 | 0 | 0 | 0 |
| m4b | 0 | 0 | 0 | 0 |
| m4c | 22 | 22 | 0 | 0 |
| m5 | 2 | 2 | 0 | 0 |
| m6 | 56 | 9 | 47 | 1440 |

## All m6 differences
- `/bindings_requiring_disposition/action_query_budget_exhausted`: 306983 -> 306971
- `/bindings_requiring_disposition/consolidation_budget_exhausted`: 587 -> 580
- `/bindings_requiring_disposition/gate_rejected_unpaid`: 4 -> 5
- `/bindings_requiring_disposition/reserve_clipped_count`: 19160910 -> 19160917
- `/characterisation/promotion/cells[27]/counts/consolidation_budget_exhausted`: 15 -> 9
- `/characterisation/promotion/cells[31]/counts/consolidation_budget_exhausted`: 6 -> 5
- `/characterisation/promotion/cells[31]/counts/gate_calls`: 2 -> 3
- `/characterisation/promotion/cells[31]/counts/gate_calls_with_entry`: 2 -> 3
- `/characterisation/promotion/cells[31]/counts/gate_rejected_unpaid`: 0 -> 1
- `/characterisation/promotion/cells[31]/counts/promotion_evaluations_accepted`: 2 -> 3
- `/gates[0]/cells[0]/tail_metrics/g61_max_conservation_err`: 8.640199666842818e-15 -> 1.2278178473934531e-14
- `/gates[0]/cells[2]/tail_metrics/g61_max_conservation_err`: 5.4569682106375695e-15 -> 7.048583938740194e-15
- `/gates[0]/cells[3]/tail_metrics/g61_max_conservation_err`: 1.546140993013978e-14 -> 3.2741809263825414e-14
- `/gates[0]/cells[4]/tail_metrics/g61_max_conservation_err`: 1.682565198279917e-14 -> 1.9099388737231494e-14
- `/gates[0]/cells[6]/tail_metrics/g61_max_conservation_err`: 1.9099388737231494e-14 -> 2.091837814077735e-14
- `/gates[0]/cells[13]/tail_metrics/g61_max_conservation_err`: 2.2737367544323207e-14 -> 3.183231456205249e-14
- `/gates[0]/cells[14]/tail_metrics/g61_max_conservation_err`: 2.000888343900442e-14 -> 2.7284841053187846e-14
- `/gates[0]/cells[15]/tail_metrics/g61_max_conservation_err`: 2.637534635141492e-14 -> 6.184563972055912e-14
- `/gates[0]/cells[17]/tail_metrics/g61_max_conservation_err`: 4.7293724492192266e-14 -> 5.820766091346741e-14
- `/gates[1]/cells[7]/notes[0]`: promotion half: exercised (completed judgements 4; gate calls 4, on 2 of 20 units (seeds)) -> promotion half: exercised (completed judgements 4; gate calls 5, on 3 of 20 units (seeds))
- `/promotion_records[128]/runs[1]/guided/record/consolidation_budget_exhausted`: 5 -> 3
- `/promotion_records[128]/runs[1]/guided_audit/counts/consolidation_budget_exhausted`: 5 -> 3
- `/promotion_records[131]/runs[1]/guided/record/consolidation_budget_exhausted`: 5 -> 3
- `/promotion_records[131]/runs[1]/guided_audit/counts/consolidation_budget_exhausted`: 5 -> 3
- `/promotion_records[132]/runs[1]/guided/record/consolidation_budget_exhausted`: 5 -> 3
- `/promotion_records[132]/runs[1]/guided_audit/counts/consolidation_budget_exhausted`: 5 -> 3
- `/promotion_records[149]/runs[1]/guided/record/consolidation_budget_exhausted`: 2 -> 1
- `/promotion_records[149]/runs[1]/guided/record/total_node_evals`: 7244756 -> 7245540
- `/promotion_records[149]/runs[1]/guided_audit/counts/consolidation_budget_exhausted`: 2 -> 1
- `/promotion_records[149]/runs[1]/guided_audit/counts/gate_calls`: 0 -> 1
- `/promotion_records[149]/runs[1]/guided_audit/counts/gate_calls_with_entry`: 0 -> 1
- `/promotion_records[149]/runs[1]/guided_audit/counts/gate_rejected_unpaid`: 0 -> 1
- `/promotion_records[149]/runs[1]/guided_audit/counts/promotion_evaluations_accepted`: 0 -> 1
- `/promotion_records[151]/runs[1]/guided/action_query_budget_exhausted`: 401 -> 395
- `/promotion_records[151]/runs[1]/guided/action_query_node_evals`: 522 -> 1627
- `/promotion_records[151]/runs[1]/guided/energy_flux_err_bits_per_symbol`: 6.366462912410498e-15 -> 8.640199666842818e-15
- `/promotion_records[151]/runs[1]/guided/flux_mdl_err_bits_per_symbol`: 8.640199666842818e-15 -> 6.8212102632969615e-15
- `/promotion_records[151]/runs[1]/guided/interventional_ticks`: 3 -> 4
- `/promotion_records[151]/runs[1]/guided/probes_lock_checked`: 3 -> 4
- `/promotion_records[151]/runs[1]/guided/record/cliff/reserve_clipped_bits`: 821.9595187037988 -> 824.6532253446226
- `/promotion_records[151]/runs[1]/guided/record/cliff/reserve_clipped_count`: 1916 -> 1936
- `/promotion_records[151]/runs[1]/guided/record/total_node_evals`: 6432343 -> 6433448
- `/promotion_records[172]/runs[1]/guided/action_query_budget_exhausted`: 145 -> 139
- `/promotion_records[172]/runs[1]/guided/energy_flux_err_bits_per_symbol`: 5.684341886080802e-15 -> 2.2737367544323206e-16
- `/promotion_records[172]/runs[1]/guided/flux_mdl_err_bits_per_symbol`: 7.73070496506989e-15 -> 2.0463630789890884e-15
- `/promotion_records[172]/runs[1]/guided/record/cliff/reserve_clipped_bits`: 925.9969117783951 -> 924.7446142870194
- `/promotion_records[172]/runs[1]/guided/record/cliff/reserve_clipped_count`: 2667 -> 2654
- `/promotion_records[172]/runs[1]/guided/record/total_node_evals`: 6659329 -> 6661610
- `/promotion_records[172]/runs[1]/guided/refutations[1][1]`: 1131 -> 1125
- `/promotion_records[172]/runs[1]/guided/refuted_cones[1]/clean_frame[0]`: 4 -> 0
- `/promotion_records[172]/runs[1]/guided/refuted_cones[1]/env_state`: C1(SpuriousForkGenerator { width: Width(4), pattern: PeriodicPattern { symbols: [3, 0, 3, 4] }, tick: 1132 }) -> C1(SpuriousForkGenerator { width: Width(4), pattern: PeriodicPattern { symbols: [3, 0, 3, 4] }, tick: 1126 })
- `/promotion_records[172]/runs[1]/guided/refuted_cones[1]/env_tick`: 1132 -> 1126
- `/promotion_records[172]/runs[1]/guided/refuted_cones[1]/registers[1]`: 0 -> 4
- `/promotion_records[172]/runs[1]/guided/refuted_cones[1]/registers[3]`: 4 -> 0
- `/promotion_records[172]/runs[1]/guided/refuted_cones[1]/replay/do_matches`: 27 -> 24
- `/promotion_records[172]/runs[1]/guided/refuted_cones[1]/tick`: 1131 -> 1125

## G7a.2 maxima (bits per symbol; limit 1e-11)
| suite | field | Clean | Noisy | unclassified | values |
|---|---|---|---|---|---|
| m4b | conservation_err_c | - | - | 1.1141310096718371e-14 | 3 |
| m4b | g4b1_max_conservation_err | 1.0186340659856796e-13 | 6.821210263296962e-14 | 1.0186340659856796e-13 | 36 |
| m4b | max_conservation_err | 1.0186340659856796e-13 | 6.821210263296962e-14 | 1.0186340659856796e-13 | 20 |
| m4c | g4c1_max_conservation_err | 3.092281986027956e-14 | 4.7293724492192266e-14 | - | 40 |
| m5 | g51_max_conservation_err | 1.127773430198431e-13 | 1.709850039333105e-13 | - | 57 |
| m5 | max_conservation_err | - | - | 1.709850039333105e-13 | 1 |
| m6 | energy_flux_err_bits_per_symbol | 4.3655745685100556e-14 | 6.912159733474254e-14 | - | 1800 |
| m6 | flux_mdl_err_bits_per_symbol | 6.548361852765083e-14 | 8.003553375601768e-14 | - | 1800 |
| m6 | g61_max_conservation_err | 6.548361852765083e-14 | 8.003553375601768e-14 | - | 27 |
| m6 | twin_energy_flux_err_bits_per_symbol | 6.184563972055912e-14 | 6.912159733474254e-14 | - | 720 |
| m6 | twin_flux_mdl_err_bits_per_symbol | 3.819877747446299e-14 | 8.003553375601768e-14 | - | 720 |

## Bindings (Phase 2 -> new; zeros included)
| suite | counter | Phase 2 | new |
|---|---|---|---|
| m2a | binding_counter_totals.sprout_budget_exhausted | 22 | 22 |
| m2a | binding_counter_totals.candidate_list_truncated | 5782 | 5782 |
| m2a | binding_counter_totals.lag_horizon_bound | 380 | 380 |
| m2a | binding_counter_totals.replay_budget_exhausted | 22 | 22 |
| m2a | cliff_counters.reserve_clipped_count | 982160 | 982160 |
| m2a | cliff_counters.reserve_clipped_bits | 1257309.0752614345 | 1257309.0752614345 |
| m2a | cliff_counters.candidate_undecidable | 11208 | 11208 |
| m2a | cliff_counters.candidate_list_truncated | 5782 | 5782 |
| m2a | cliff_counters.lag_horizon_bound | 380 | 380 |
| m2a | cliff_counters.lag_deepening_steps | 14626 | 14626 |
| m2a | cliff_counters.sprout_budget_exhausted | 22 | 22 |
| m2a | cliff_counters.replay_budget_exhausted | 22 | 22 |
| m2a | cliff_counters.lag_bound_no_growth | 380 | 380 |
| m2b | binding_counter_totals.candidate_list_truncated | 2755 | 2755 |
| m2b | cliff_counters.reserve_clipped_count | 2106976 | 2106976 |
| m2b | cliff_counters.reserve_clipped_bits | 1436800.58637858 | 1436800.58637858 |
| m2b | cliff_counters.candidate_undecidable | 10342 | 10342 |
| m2b | cliff_counters.candidate_list_truncated | 2755 | 2755 |
| m2b | cliff_counters.lag_deepening_steps | 6204 | 6204 |
| m3 | binding_counter_totals.candidate_list_truncated | 43098 | 43098 |
| m3 | cliff_counters.reserve_clipped_count | 94053666 | 94053666 |
| m3 | cliff_counters.reserve_clipped_bits | 55326234.50242781 | 55326234.50242781 |
| m3 | cliff_counters.candidate_undecidable | 69339 | 69339 |
| m3 | cliff_counters.candidate_list_truncated | 43098 | 43098 |
| m3 | cliff_counters.lag_deepening_steps | 99462 | 99462 |
| m4a | binding_counter_totals.sprout_budget_exhausted | 1232 | 1232 |
| m4a | binding_counter_totals.candidate_list_truncated | 4562 | 4562 |
| m4a | binding_counter_totals.lag_horizon_bound | 2 | 2 |
| m4a | binding_counter_totals.replay_budget_exhausted | 940 | 940 |
| m4a | binding_counter_totals.eval_cap_exhausted | 232 | 232 |
| m4a | binding_counter_totals.episode_envelope_exhausted | 61 | 61 |
| m4a | binding_counter_totals.surgery_cap_exhausted | 1 | 1 |
| m4a | cliff_counters.reserve_clipped_count | 25815945 | 25815945 |
| m4a | cliff_counters.reserve_clipped_bits | 11701956.55183816 | 11701956.55183816 |
| m4a | cliff_counters.candidate_undecidable | 15444 | 15444 |
| m4a | cliff_counters.candidate_list_truncated | 4562 | 4562 |
| m4a | cliff_counters.lag_horizon_bound | 2 | 2 |
| m4a | cliff_counters.lag_deepening_steps | 14282 | 14282 |
| m4a | cliff_counters.sprout_budget_exhausted | 1232 | 1232 |
| m4a | cliff_counters.replay_budget_exhausted | 940 | 940 |
| m4a | cliff_counters.eval_cap_exhausted | 232 | 232 |
| m4a | cliff_counters.episode_envelope_exhausted | 61 | 61 |
| m4a | cliff_counters.surgery_cap_exhausted | 1 | 1 |
| m4a | cliff_counters.lag_bound_no_growth | 1 | 1 |
| m4a | cliff_counters.lag_bound_no_winner | 1 | 1 |
| m4b | binding_counter_totals.sprout_budget_exhausted | 218 | 218 |
| m4b | binding_counter_totals.candidate_list_truncated | 2956 | 2956 |
| m4b | binding_counter_totals.lag_horizon_bound | 2 | 2 |
| m4b | binding_counter_totals.eval_cap_exhausted | 164 | 164 |
| m4b | binding_counter_totals.episode_envelope_exhausted | 53 | 53 |
| m4b | binding_counter_totals.surgery_cap_exhausted | 1 | 1 |
| m4b | cliff_counters.reserve_clipped_count | 19648856 | 19648856 |
| m4b | cliff_counters.reserve_clipped_bits | 7124594.290445523 | 7124594.290445523 |
| m4b | cliff_counters.candidate_undecidable | 9489 | 9489 |
| m4b | cliff_counters.candidate_list_truncated | 2956 | 2956 |
| m4b | cliff_counters.lag_horizon_bound | 2 | 2 |
| m4b | cliff_counters.lag_deepening_steps | 3872 | 3872 |
| m4b | cliff_counters.sprout_budget_exhausted | 218 | 218 |
| m4b | cliff_counters.eval_cap_exhausted | 164 | 164 |
| m4b | cliff_counters.episode_envelope_exhausted | 53 | 53 |
| m4b | cliff_counters.surgery_cap_exhausted | 1 | 1 |
| m4b | cliff_counters.lag_bound_no_growth | 1 | 1 |
| m4b | cliff_counters.lag_bound_no_winner | 1 | 1 |
| m4c | binding_counter_totals.sprout_budget_exhausted | 96369 | 96369 |
| m4c | binding_counter_totals.candidate_list_truncated | 5363 | 5363 |
| m4c | binding_counter_totals.ring_period_bound | 6 | 6 |
| m4c | binding_counter_totals.eval_cap_exhausted | 89863 | 89863 |
| m4c | binding_counter_totals.episode_envelope_exhausted | 6596 | 6596 |
| m4c | binding_counter_totals.surgery_cap_exhausted | 1 | 1 |
| m4c | cliff_counters.reserve_clipped_count | 7276557 | 7276557 |
| m4c | cliff_counters.reserve_clipped_bits | 5757593.709728363 | 5757593.709728363 |
| m4c | cliff_counters.candidate_undecidable | 15390 | 15390 |
| m4c | cliff_counters.candidate_list_truncated | 5363 | 5363 |
| m4c | cliff_counters.ring_period_bound | 6 | 6 |
| m4c | cliff_counters.lag_deepening_steps | 23684 | 23684 |
| m4c | cliff_counters.sprout_budget_exhausted | 96369 | 96369 |
| m4c | cliff_counters.eval_cap_exhausted | 89863 | 89863 |
| m4c | cliff_counters.episode_envelope_exhausted | 6596 | 6596 |
| m4c | cliff_counters.surgery_cap_exhausted | 1 | 1 |
| m5 | binding_counter_totals.sprout_budget_exhausted | 26640 | 26640 |
| m5 | binding_counter_totals.candidate_list_truncated | 77797 | 77797 |
| m5 | binding_counter_totals.lag_horizon_bound | 592 | 592 |
| m5 | binding_counter_totals.ring_period_bound | 176 | 176 |
| m5 | binding_counter_totals.eval_cap_exhausted | 26640 | 26640 |
| m5 | cliff_counters.reserve_clipped_count | 23604253 | 23604253 |
| m5 | cliff_counters.reserve_clipped_bits | 31882782.932226278 | 31882782.932226278 |
| m5 | cliff_counters.candidate_undecidable | 63490 | 63490 |
| m5 | cliff_counters.candidate_list_truncated | 77797 | 77797 |
| m5 | cliff_counters.lag_horizon_bound | 592 | 592 |
| m5 | cliff_counters.ring_period_bound | 176 | 176 |
| m5 | cliff_counters.lag_deepening_steps | 157092 | 157092 |
| m5 | cliff_counters.sprout_budget_exhausted | 26640 | 26640 |
| m5 | cliff_counters.eval_cap_exhausted | 26640 | 26640 |
| m5 | cliff_counters.lag_bound_no_growth | 473 | 473 |
| m5 | cliff_counters.lag_bound_no_winner | 119 | 119 |
| m6 | action_query_budget_exhausted | 306983 | 306971 |
| m6 | candidate_list_truncated | 96338 | 96338 |
| m6 | candidate_undecidable | 98655 | 98655 |
| m6 | consolidation_budget_exhausted | 587 | 580 |
| m6 | episode_envelope_exhausted | 17411 | 17411 |
| m6 | eval_cap_exhausted | 40681 | 40681 |
| m6 | gate_rejected_unpaid | 4 | 5 |
| m6 | lag_deepening_steps | 150827 | 150827 |
| m6 | lock_blocked_by_growth_guard | 1965 | 1965 |
| m6 | lock_guard_short_buffer | 539677 | 539677 |
| m6 | refutation_cones_lost | 268 | 268 |
| m6 | reserve_clipped_count | 19160910 | 19160917 |
| m6 | sprout_budget_exhausted | 58138 | 58138 |
| m6 | surgery_cap_exhausted | 46 | 46 |

## m6 changed units
| index | task | width | regime | seed | schedule | arm | counterexamples_stored | promotion_evaluations | changed paths |
|---|---|---|---|---|---|---|---|---|---|
| 128 | C1 | 4 | clean | 8 | S-B | guided | 1 | 3 | 2: guided/record/consolidation_budget_exhausted, guided_audit/counts/consolidation_budget_exhausted |
| 131 | C1 | 4 | clean | 11 | S-B | guided | 1 | 3 | 2: guided/record/consolidation_budget_exhausted, guided_audit/counts/consolidation_budget_exhausted |
| 132 | C1 | 4 | clean | 12 | S-B | guided | 1 | 3 | 2: guided/record/consolidation_budget_exhausted, guided_audit/counts/consolidation_budget_exhausted |
| 149 | C1 | 4 | noisy_q0.01 | 9 | S-B | guided | 1 | 2 | 7: guided/record/consolidation_budget_exhausted, guided/record/total_node_evals, guided_audit/counts/consolidation_budget_exhausted, guided_audit/counts/gate_calls, guided_audit/counts/gate_calls_with_entry, guided_audit/counts/gate_rejected_unpaid, guided_audit/counts/promotion_evaluations_accepted |
| 151 | C1 | 4 | noisy_q0.01 | 11 | S-B | guided | 1 | 3 | 9: guided/action_query_budget_exhausted, guided/action_query_node_evals, guided/energy_flux_err_bits_per_symbol, guided/flux_mdl_err_bits_per_symbol, guided/interventional_ticks, guided/probes_lock_checked, guided/record/cliff/reserve_clipped_bits, guided/record/cliff/reserve_clipped_count, guided/record/total_node_evals |
| 172 | C1 | 4 | noisy_q0.025 | 12 | S-B | guided | 2 | 2 | 14: guided/action_query_budget_exhausted, guided/energy_flux_err_bits_per_symbol, guided/flux_mdl_err_bits_per_symbol, guided/record/cliff/reserve_clipped_bits, guided/record/cliff/reserve_clipped_count, guided/record/total_node_evals, guided/refutations[1][1], guided/refuted_cones[1]/clean_frame[0], guided/refuted_cones[1]/env_state, guided/refuted_cones[1]/env_tick, guided/refuted_cones[1]/registers[1], guided/refuted_cones[1]/registers[3], guided/refuted_cones[1]/replay/do_matches, guided/refuted_cones[1]/tick |

## Correction to "m6 limit 2 over all g61 cells"
The nine rows marked NO with twin max None are cells 18 to 26 (the C3 cells). They have no `promotion_records`, so the maximum is over the Phase 2 value alone. Each is unchanged (new = Phase 2), so limit 2 holds for them. All 27 g61 cells hold: 18 with twin values (9 changed) and 9 without.

## G4C.5 (gates[4] of the m4c report)
passed = true, 399 of 400 cases (the one failure, `T4:UnrelatedControl:k2:noisy:seed=0`, is the same as in Phase 2; gates[4] is identical to Phase 2). `T4:UnrelatedControl:k1:clean`: 20 of 20 successes; `arm_b_unrelated_retired_count` = 20 of 20 seeds (tail metric `g4c5_arm_b_retired_episodes` = 20).

## Not shown
m4c and m5 have no separate source field: a rise there is attributed to the source episodes by the 3a diff and the absence of other differences, not measured. The m6 changed units show the necessary sign of a reserve charge (stored counterexamples and promotion evaluations); no report field gives the charge itself.
