# M7a Phase 4 tables, commit 1104275

For [the Phase 4 record](phase4_record.md). Built from the `event_search_table` of the saved 20-seed reports. Every row by task, width, regime and port, with both guard counters, is in `scratchpad/m7/phase4_table_1104275.csv` (uncommitted).

- SHA-256 of that file: `6c125dbc8006c6aade13bd88a08e80fd62d4d4cec03b3dd8537c44b1eb52eca5`; of the tables file it corrects, `phase4_tables_1104275.md`: `c359c3cb153c8eccaf68ae95f46387f2796297c5bdef37fe732a51bcaed2dc60`.
- **Never add rows of different arms.** Some arms are forks or copies of others and share ticks. The sums per suite in the uncorrected file did this and are withdrawn.
- **`m4b`:** in five tasks no episode reached a sleep onset, so arms B and C are copies of A. They are on their own lines here. In two other noisy tasks, 1 and 3 episodes are copies that the report cannot separate; they are still inside B and C.
- A wrong ring is one whose delay count is not the period of the clean stream. It is counted once per suspension. This is an upper bound, not a count of errors. For `m6` arms that act, the period is that of the passive stream.
- N/A: the period was not computed. No ring was suspended in those rows.

## Sums per arm, over tasks, regimes and ports

| Suite | Family | Arm | Rows | N/A | Suspensions | Short buffer | Growth guard | Rings suspended | Wrong |
| :--- | :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| m2a | G2A.1 | coupled | 39 | 0 | 660 | 3,960 | 0 | 0 | 0 |
| m2a | G2A.1 | marginal | 15 | 0 | 20 | 0 | 40 | 0 | 0 |
| m2a | G2A.2 | learner | 29 | 0 | 440 | 460 | 0 | 200 | 160 |
| m2a | G2A.3 | multi | 36 | 0 | 980 | 1,780 | 0 | 0 | 0 |
| m2a | G2A.3 | solo | 16 | 0 | 580 | 1,380 | 0 | 0 | 0 |
| m2a | G2A.4 | learner | 23 | 0 | 85 | 75,695 | 523 | 0 | 0 |
| m2a | G2A.5 | learner | 12 | 12 | 160 | 620 | 0 | 0 | 0 |
| m2b | G2B.1b | learner | 23 | 0 | 480 | 4,900 | 0 | 40 | 40 |
| m2b | G2B.2 | learner | 26 | 6 | 420 | 1,060 | 0 | 80 | 80 |
| m2b | G2B.3a | learner | 4 | 0 | 40 | 0 | 0 | 0 | 0 |
| m2b | G2B.4 | learner | 17 | 0 | 149 | 50,116 | 70,691 | 59 | 59 |
| m2b | G2B.5 | no_redundancy | 6 | 0 | 140 | 0 | 0 | 40 | 40 |
| m2b | G2B.5 | redundancy | 6 | 0 | 100 | 0 | 0 | 40 | 40 |
| m3 | G3.1 | learner | 432 | 0 | 0 | 100,355 | 0 | 0 | 0 |
| m3 | G3.2 | D0Dead | 63 | 0 | 326 | 28,772 | 209 | 80 | 80 |
| m3 | G3.2 | D1AddZero | 48 | 0 | 306 | 28,212 | 209 | 80 | 80 |
| m3 | G3.2 | D2OneFire | 48 | 0 | 306 | 26,834 | 206 | 80 | 80 |
| m3 | G3.2 | D3MulZero | 48 | 0 | 306 | 28,212 | 209 | 80 | 80 |
| m3 | G3.2 | D4MulOne | 48 | 0 | 306 | 28,212 | 209 | 80 | 80 |
| m3 | G3.2 | D5CancelSub | 48 | 0 | 306 | 28,214 | 209 | 80 | 80 |
| m3 | G3.2 | D6Involution | 48 | 0 | 306 | 28,212 | 209 | 80 | 80 |
| m3 | G3.2 | D7aFakeComparator | 63 | 0 | 326 | 29,666 | 209 | 80 | 80 |
| m3 | G3.2 | D7bAgreementGate | 48 | 0 | 306 | 28,950 | 209 | 80 | 80 |
| m3 | G3.3 | D0Dead | 63 | 0 | 326 | 30,843 | 208 | 80 | 80 |
| m3 | G3.3 | D1AddZero | 48 | 0 | 306 | 30,515 | 210 | 80 | 80 |
| m3 | G3.3 | D2OneFire | 48 | 0 | 306 | 30,403 | 210 | 80 | 80 |
| m3 | G3.3 | D3MulZero | 48 | 0 | 306 | 30,515 | 210 | 80 | 80 |
| m3 | G3.3 | D4MulOne | 48 | 0 | 306 | 30,515 | 210 | 80 | 80 |
| m3 | G3.3 | D5CancelSub | 48 | 0 | 306 | 30,527 | 210 | 80 | 80 |
| m3 | G3.3 | D6Involution | 48 | 0 | 306 | 31,343 | 198 | 80 | 80 |
| m3 | G3.3 | D7aFakeComparator | 63 | 0 | 326 | 31,376 | 210 | 80 | 80 |
| m3 | G3.3 | D7bAgreementGate | 48 | 0 | 306 | 31,048 | 212 | 80 | 80 |
| m3 | G3.4 | split_tax_on | 69 | 0 | 3,077 | 91,559 | 310,852 | 180 | 180 |
| m3 | G3.5a | baseline/D1AddZero | 21 | 0 | 120 | 2,640 | 0 | 40 | 40 |
| m3 | G3.5a | baseline/D2OneFire | 21 | 0 | 120 | 2,640 | 0 | 40 | 40 |
| m3 | G3.5a | baseline/D3MulZero | 21 | 0 | 120 | 2,640 | 0 | 40 | 40 |
| m3 | G3.5a | baseline/D4MulOne | 21 | 0 | 120 | 2,640 | 0 | 40 | 40 |
| m3 | G3.5a | baseline/D5CancelSub | 21 | 0 | 120 | 2,640 | 0 | 40 | 40 |
| m3 | G3.5a | baseline/D6Involution | 21 | 0 | 120 | 2,640 | 0 | 40 | 40 |
| m3 | G3.5a | baseline/D7bAgreementGate | 21 | 0 | 120 | 2,640 | 0 | 40 | 40 |
| m3 | G3.5b | split_tax_off | 69 | 0 | 3,076 | 89,795 | 310,925 | 179 | 179 |
| m3 | G3.5b | split_tax_off/Established/D0Dead | 16 | 0 | 80 | 1,600 | 0 | 40 | 40 |
| m3 | G3.5b | split_tax_off/Established/D1AddZero | 16 | 0 | 80 | 1,600 | 0 | 40 | 40 |
| m3 | G3.5b | split_tax_off/Established/D4MulOne | 16 | 0 | 80 | 1,600 | 0 | 40 | 40 |
| m3 | G3.5b | split_tax_off/Established/D5CancelSub | 16 | 0 | 80 | 1,600 | 0 | 40 | 40 |
| m3 | G3.5b | split_tax_off/Established/D7bAgreementGate | 16 | 0 | 80 | 1,600 | 0 | 40 | 40 |
| m3 | G3.5b | split_tax_off/Juvenile/D0Dead | 16 | 0 | 80 | 1,600 | 0 | 40 | 40 |
| m3 | G3.5b | split_tax_off/Juvenile/D1AddZero | 16 | 0 | 80 | 1,600 | 0 | 40 | 40 |
| m3 | G3.5b | split_tax_off/Juvenile/D4MulOne | 16 | 0 | 80 | 1,600 | 0 | 40 | 40 |
| m3 | G3.5b | split_tax_off/Juvenile/D5CancelSub | 16 | 0 | 80 | 1,600 | 0 | 40 | 40 |
| m3 | G3.5b | split_tax_off/Juvenile/D7bAgreementGate | 16 | 0 | 80 | 1,600 | 0 | 40 | 40 |
| m4a | paired | S-A | 55 | 0 | 589 | 112,042 | 6,459 | 210 | 202 |
| m4a | paired | S-B | 79 | 0 | 622 | 202,494 | 14,105 | 232 | 222 |
| m4a | paired | wake | 92 | 0 | 1,146 | 219,729 | 30,237 | 475 | 344 |
| m4b | paired | A | 40 | 0 | 836 | 157,667 | 8,886 | 468 | 344 |
| m4b | paired | B | 27 | 0 | 450 | 74,220 | 8,723 | 204 | 202 |
| m4b | paired | B (copies of A) | 13 | 0 | 140 | 81,616 | 174 | 140 | 20 |
| m4b | paired | C | 27 | 0 | 450 | 74,315 | 8,609 | 204 | 202 |
| m4b | paired | C (copies of A) | 13 | 0 | 140 | 81,616 | 174 | 140 | 20 |
| m4c | source | source | 72 | 0 | 928 | 138,539 | 21,566 | 0 | 0 |
| m4c | source | wake_reference | 72 | 0 | 1,388 | 118,357 | 22,404 | 0 | 0 |
| m4c | target | A | 72 | 0 | 408 | 92,852 | 809,573 | 0 | 0 |
| m4c | target | B | 72 | 0 | 189 | 73,841 | 682,527 | 0 | 0 |
| m4c | target | C | 72 | 0 | 228 | 79,019 | 157,788 | 0 | 0 |
| m5 | G5.3a | bitsliced_k1 | 256 | 0 | 2,917 | 132,674 | 962,084 | 53 | 0 |
| m5 | G5.3a | native_k | 48 | 0 | 191 | 122,980 | 74,504 | 61 | 60 |
| m5 | G5.3b | binary_match_mismatch | 36 | 0 | 144 | 67,385 | 39,979 | 101 | 41 |
| m5 | G5.3b | graded_residual | 36 | 0 | 175 | 104,225 | 54,093 | 106 | 106 |
| m5 | G5.4 | arm_a_scratch | 6 | 0 | 80 | 0 | 0 | 0 | 0 |
| m5 | G5.4 | arm_b_unrelated_trunc | 6 | 0 | 80 | 0 | 0 | 0 | 0 |
| m5 | G5.4 | arm_c_related_trunc | 6 | 0 | 0 | 0 | 0 | 0 | 0 |
| m5 | G5.5 | heterogeneous_w2 | 36 | 0 | 302 | 32,245 | 2,480 | 142 | 140 |
| m5 | G5.5 | homogeneous_k_hi | 36 | 0 | 372 | 279,053 | 102,897 | 188 | 168 |
| m5 | K8Audit | k8_audit | 8 | 0 | 60 | 8,318 | 200 | 60 | 60 |
| m5 | source | source | 20 | 20 | 40 | 0 | 0 | 0 | 0 |
| m5 | source | wake_reference | 20 | 20 | 40 | 0 | 0 | 0 | 0 |
| m6 | census | I | 72 | 0 | 258 | 185,124 | 71,999 | 89 | 73 |
| m6 | census | I-Rand | 72 | 0 | 279 | 152,217 | 66,709 | 54 | 38 |
| m6 | passive | P-S(S-A) | 72 | 0 | 254 | 131,465 | 46,655 | 33 | 26 |
| m6 | passive | P-S(S-B) | 72 | 0 | 316 | 132,494 | 44,837 | 33 | 26 |
| m6 | passive | P-W | 72 | 0 | 323 | 144,202 | 80,801 | 33 | 26 |
| m6 | passive | X-O | 45 | 0 | 87 | 68,242 | 4,248 | 65 | 51 |
| m6 | passive | X-U | 72 | 0 | 221 | 96,212 | 3,676 | 144 | 130 |
| m6 | promotion | S-A/I | 45 | 0 | 173 | 115,597 | 48,691 | 75 | 60 |
| m6 | promotion | S-A/P-S(S-A) | 45 | 0 | 166 | 84,061 | 24,338 | 17 | 13 |
| m6 | promotion | S-B/I | 45 | 0 | 200 | 114,687 | 44,376 | 75 | 60 |
| m6 | promotion | S-B/P-S(S-B) | 45 | 0 | 190 | 84,933 | 23,294 | 20 | 13 |

## Every row with a wrong ring suspended

`=A` marks an `m4b` row that is a copy of the A row. `Delays` is `delay count:number of rings`.

| Suite | Family | Arm | Task | k | Regime | Port | Runs | Susp. | Law wakes | Period | Wrong | Delays |
| :--- | :--- | :--- | :--- | ---: | :--- | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| m2a | G2A.2 | learner | G2A.2:DeepLag(d=5,k=2) | 2 | Clean | 1 | 20 | 40 | 20 | 4094 | 40 | 5:40 |
| m2a | G2A.2 | learner | G2A.2:DeepLag(d=6,k=2) | 2 | Clean | 1 | 20 | 40 | 20 | 4094 | 40 | 6:40 |
| m2a | G2A.2 | learner | G2A.2:DeepLag(d=8,k=2) | 2 | Clean | 1 | 20 | 40 | 20 | 4094 | 40 | 8:40 |
| m2a | G2A.2 | learner | G2A.2:TphDelayedAffine(d=3,k=2) | 2 | Clean | 1 | 20 | 40 | 20 | 62 | 40 | 0:40 |
| m2b | G2B.1b | learner | G2B.1b:T2_DelayedAffine(TPH) | 2 | Clean | 1 | 20 | 40 | 20 | 62 | 40 | 0:40 |
| m2b | G2B.2 | learner | G2B.2:MV_Affine_k2_Comb | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m2b | G2B.2 | learner | G2B.2:MV_Affine_k2_Comb | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m2b | G2B.2 | learner | G2B.2:MV_Eqz_k2_Comb | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m2b | G2B.2 | learner | G2B.2:MV_Eqz_k2_Comb | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 2:20 |
| m2b | G2B.4 | learner | G2B.4:MV_AllChNoise_k2 | 2 | Noisy | 2 | 20 | 20 | 31 | 4094 | 20 | 1:20 |
| m2b | G2B.4 | learner | G2B.4:MV_TargetNoise_k2 | 2 | Noisy | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m2b | G2B.4 | learner | G2B.4:MV_TargetNoise_k2 | 2 | Noisy | 2 | 20 | 19 | 28 | 4094 | 19 | 1:19 |
| m2b | G2B.5 | no_redundancy | G2B.5:MV_Fault_k2 | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m2b | G2B.5 | no_redundancy | G2B.5:MV_Fault_k2 | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m2b | G2B.5 | redundancy | G2B.5:MV_Fault_k2 | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m2b | G2B.5 | redundancy | G2B.5:MV_Fault_k2 | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D0Dead | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D0Dead | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D0Dead | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 0 | 20 | 20 | 48 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D0Dead | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 2 | 20 | 20 | 53 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D1AddZero | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D1AddZero | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D1AddZero | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 0 | 20 | 20 | 48 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D1AddZero | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 2 | 20 | 20 | 53 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D2OneFire | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D2OneFire | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D2OneFire | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 0 | 20 | 20 | 48 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D2OneFire | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 2 | 20 | 20 | 50 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D3MulZero | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D3MulZero | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D3MulZero | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 0 | 20 | 20 | 48 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D3MulZero | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 2 | 20 | 20 | 53 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D4MulOne | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D4MulOne | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D4MulOne | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 0 | 20 | 20 | 48 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D4MulOne | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 2 | 20 | 20 | 53 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D5CancelSub | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D5CancelSub | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D5CancelSub | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 0 | 20 | 20 | 48 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D5CancelSub | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 2 | 20 | 20 | 53 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D6Involution | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D6Involution | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D6Involution | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 0 | 20 | 20 | 48 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D6Involution | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 2 | 20 | 20 | 53 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D7aFakeComparator | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D7aFakeComparator | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D7aFakeComparator | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 0 | 20 | 20 | 48 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D7aFakeComparator | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 2 | 20 | 20 | 53 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D7bAgreementGate | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D7bAgreementGate | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D7bAgreementGate | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 0 | 20 | 20 | 48 | 4094 | 20 | 1:20 |
| m3 | G3.2 | D7bAgreementGate | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 2 | 20 | 20 | 53 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D0Dead | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D0Dead | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D0Dead | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 0 | 20 | 20 | 48 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D0Dead | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 2 | 20 | 20 | 53 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D1AddZero | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D1AddZero | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D1AddZero | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 0 | 20 | 20 | 48 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D1AddZero | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 2 | 20 | 20 | 53 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D2OneFire | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D2OneFire | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D2OneFire | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 0 | 20 | 20 | 48 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D2OneFire | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 2 | 20 | 20 | 51 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D3MulZero | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D3MulZero | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D3MulZero | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 0 | 20 | 20 | 48 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D3MulZero | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 2 | 20 | 20 | 53 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D4MulOne | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D4MulOne | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D4MulOne | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 0 | 20 | 20 | 48 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D4MulOne | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 2 | 20 | 20 | 53 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D5CancelSub | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D5CancelSub | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D5CancelSub | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 0 | 20 | 20 | 48 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D5CancelSub | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 2 | 20 | 20 | 53 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D6Involution | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D6Involution | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D6Involution | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 0 | 20 | 20 | 48 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D6Involution | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 2 | 20 | 20 | 53 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D7aFakeComparator | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D7aFakeComparator | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D7aFakeComparator | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 0 | 20 | 20 | 48 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D7aFakeComparator | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 2 | 20 | 20 | 53 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D7bAgreementGate | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D7bAgreementGate | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D7bAgreementGate | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 0 | 20 | 20 | 48 | 4094 | 20 | 1:20 |
| m3 | G3.3 | D7bAgreementGate | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 2 | 20 | 20 | 53 | 4094 | 20 | 1:20 |
| m3 | G3.4 | split_tax_on | T2_DelayedAffine(d=3,k=2)(TicksPerHop,eps=0.00) | 2 | Clean | 1 | 20 | 120 | 100 | 62 | 120 | 0:120 |
| m3 | G3.4 | split_tax_on | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 100 | 4094 | 20 | 1:20 |
| m3 | G3.4 | split_tax_on | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 100 | 4094 | 20 | 1:20 |
| m3 | G3.4 | split_tax_on | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 2 | 20 | 20 | 62 | 4094 | 20 | 1:20 |
| m3 | G3.5a | baseline/D1AddZero | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5a | baseline/D1AddZero | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5a | baseline/D2OneFire | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5a | baseline/D2OneFire | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5a | baseline/D3MulZero | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5a | baseline/D3MulZero | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5a | baseline/D4MulOne | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5a | baseline/D4MulOne | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5a | baseline/D5CancelSub | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5a | baseline/D5CancelSub | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5a | baseline/D6Involution | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5a | baseline/D6Involution | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5a | baseline/D7bAgreementGate | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5a | baseline/D7bAgreementGate | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5b | split_tax_off | T2_DelayedAffine(d=3,k=2)(TicksPerHop,eps=0.00) | 2 | Clean | 1 | 20 | 120 | 100 | 62 | 120 | 0:120 |
| m3 | G3.5b | split_tax_off | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 100 | 4094 | 20 | 1:20 |
| m3 | G3.5b | split_tax_off | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 100 | 4094 | 20 | 1:20 |
| m3 | G3.5b | split_tax_off | T2_MultiViewCoupled(k=2)(Combinational,eps=0.05) | 2 | Noisy | 2 | 20 | 19 | 62 | 4094 | 19 | 1:19 |
| m3 | G3.5b | split_tax_off/Established/D0Dead | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5b | split_tax_off/Established/D0Dead | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5b | split_tax_off/Established/D1AddZero | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5b | split_tax_off/Established/D1AddZero | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5b | split_tax_off/Established/D4MulOne | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5b | split_tax_off/Established/D4MulOne | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5b | split_tax_off/Established/D5CancelSub | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5b | split_tax_off/Established/D5CancelSub | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5b | split_tax_off/Established/D7bAgreementGate | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5b | split_tax_off/Established/D7bAgreementGate | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5b | split_tax_off/Juvenile/D0Dead | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5b | split_tax_off/Juvenile/D0Dead | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5b | split_tax_off/Juvenile/D1AddZero | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5b | split_tax_off/Juvenile/D1AddZero | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5b | split_tax_off/Juvenile/D4MulOne | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5b | split_tax_off/Juvenile/D4MulOne | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5b | split_tax_off/Juvenile/D5CancelSub | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5b | split_tax_off/Juvenile/D5CancelSub | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5b | split_tax_off/Juvenile/D7bAgreementGate | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m3 | G3.5b | split_tax_off/Juvenile/D7bAgreementGate | T2_MultiViewCoupled(k=2)(Combinational,eps=0.00) | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m4a | paired | S-A | SP:ChannelFault:k2:clean | 2 | clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m4a | paired | S-A | SP:ChannelFault:k2:clean | 2 | clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m4a | paired | S-A | SP:MV_Lfsr:k2:clean | 2 | clean | 0 | 20 | 20 | 40 | 4094 | 20 | 1:20 |
| m4a | paired | S-A | SP:MV_Lfsr:k2:clean | 2 | clean | 2 | 20 | 20 | 40 | 4094 | 20 | 1:20 |
| m4a | paired | S-A | SP:MV_Periodic:k2:clean | 2 | clean | 0 | 20 | 60 | 40 | 6 | 60 | 1:60 |
| m4a | paired | S-A | SP:MV_Periodic:k2:clean | 2 | clean | 1 | 20 | 60 | 40 | 6 | 60 | 4:60 |
| m4a | paired | S-A | SP:MV_Periodic:k2:noisy | 2 | noisy | 2 | 20 | 2 | 41 | 6 | 2 | 1:2 |
| m4a | paired | S-B | SP:ChannelFault:k2:clean | 2 | clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m4a | paired | S-B | SP:ChannelFault:k2:clean | 2 | clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m4a | paired | S-B | SP:MV_Lfsr:k2:clean | 2 | clean | 0 | 20 | 20 | 40 | 4094 | 20 | 1:20 |
| m4a | paired | S-B | SP:MV_Lfsr:k2:clean | 2 | clean | 2 | 20 | 20 | 40 | 4094 | 20 | 1:20 |
| m4a | paired | S-B | SP:MV_Lfsr:k2:noisy | 2 | noisy | 2 | 20 | 20 | 50 | 4094 | 20 | 1:20 |
| m4a | paired | S-B | SP:MV_Periodic:k2:clean | 2 | clean | 0 | 20 | 60 | 40 | 6 | 60 | 1:60 |
| m4a | paired | S-B | SP:MV_Periodic:k2:clean | 2 | clean | 1 | 20 | 60 | 40 | 6 | 60 | 4:60 |
| m4a | paired | S-B | SP:MV_Periodic:k2:noisy | 2 | noisy | 2 | 20 | 2 | 41 | 6 | 2 | 1:2 |
| m4a | paired | wake | SP:ChannelFault:k2:clean | 2 | clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m4a | paired | wake | SP:ChannelFault:k2:clean | 2 | clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m4a | paired | wake | SP:MV_Lfsr:k2:clean | 2 | clean | 0 | 20 | 20 | 100 | 4094 | 20 | 1:20 |
| m4a | paired | wake | SP:MV_Lfsr:k2:clean | 2 | clean | 2 | 20 | 20 | 100 | 4094 | 20 | 1:20 |
| m4a | paired | wake | SP:MV_Lfsr:k2:noisy | 2 | noisy | 2 | 20 | 20 | 62 | 4094 | 20 | 1:20 |
| m4a | paired | wake | SP:MV_Periodic:k2:clean | 2 | clean | 0 | 20 | 120 | 100 | 6 | 120 | 1:120 |
| m4a | paired | wake | SP:MV_Periodic:k2:clean | 2 | clean | 1 | 20 | 120 | 100 | 6 | 120 | 4:120 |
| m4a | paired | wake | SP:MV_Periodic:k2:noisy | 2 | noisy | 1 | 20 | 2 | 67 | 6 | 1 | 4:1 6:1 |
| m4a | paired | wake | SP:MV_Periodic:k2:noisy | 2 | noisy | 2 | 20 | 3 | 52 | 6 | 3 | 1:3 |
| m4b | paired | A | SP:ChannelFault:k2:clean | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m4b | paired | A | SP:ChannelFault:k2:clean | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m4b | paired | A | SP:MV_Lfsr:k2:clean | 2 | Clean | 0 | 20 | 20 | 100 | 4094 | 20 | 1:20 |
| m4b | paired | A | SP:MV_Lfsr:k2:clean | 2 | Clean | 2 | 20 | 20 | 100 | 4094 | 20 | 1:20 |
| m4b | paired | A | SP:MV_Lfsr:k2:noisy | 2 | Noisy | 2 | 20 | 20 | 62 | 4094 | 20 | 1:20 |
| m4b | paired | A | SP:MV_Periodic:k2:clean | 2 | Clean | 0 | 20 | 120 | 100 | 6 | 120 | 1:120 |
| m4b | paired | A | SP:MV_Periodic:k2:clean | 2 | Clean | 1 | 20 | 120 | 100 | 6 | 120 | 4:120 |
| m4b | paired | A | SP:MV_Periodic:k2:noisy | 2 | Noisy | 1 | 20 | 2 | 67 | 6 | 1 | 4:1 6:1 |
| m4b | paired | A | SP:MV_Periodic:k2:noisy | 2 | Noisy | 2 | 20 | 3 | 52 | 6 | 3 | 1:3 |
| m4b | paired | B | SP:ChannelFault:k2:clean | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m4b | paired | B | SP:ChannelFault:k2:clean | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m4b | paired | B | SP:MV_Lfsr:k2:clean | 2 | Clean | 0 | 20 | 20 | 40 | 4094 | 20 | 1:20 |
| m4b | paired | B | SP:MV_Lfsr:k2:clean | 2 | Clean | 2 | 20 | 20 | 40 | 4094 | 20 | 1:20 |
| m4b | paired | B =A | SP:MV_Lfsr:k2:noisy | 2 | Noisy | 2 | 20 | 20 | 62 | 4094 | 20 | 1:20 |
| m4b | paired | B | SP:MV_Periodic:k2:clean | 2 | Clean | 0 | 20 | 60 | 40 | 6 | 60 | 1:60 |
| m4b | paired | B | SP:MV_Periodic:k2:clean | 2 | Clean | 1 | 20 | 60 | 40 | 6 | 60 | 4:60 |
| m4b | paired | B | SP:MV_Periodic:k2:noisy | 2 | Noisy | 2 | 20 | 2 | 41 | 6 | 2 | 1:2 |
| m4b | paired | C | SP:ChannelFault:k2:clean | 2 | Clean | 0 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m4b | paired | C | SP:ChannelFault:k2:clean | 2 | Clean | 2 | 20 | 20 | 20 | 4094 | 20 | 1:20 |
| m4b | paired | C | SP:MV_Lfsr:k2:clean | 2 | Clean | 0 | 20 | 20 | 40 | 4094 | 20 | 1:20 |
| m4b | paired | C | SP:MV_Lfsr:k2:clean | 2 | Clean | 2 | 20 | 20 | 40 | 4094 | 20 | 1:20 |
| m4b | paired | C =A | SP:MV_Lfsr:k2:noisy | 2 | Noisy | 2 | 20 | 20 | 62 | 4094 | 20 | 1:20 |
| m4b | paired | C | SP:MV_Periodic:k2:clean | 2 | Clean | 0 | 20 | 60 | 40 | 6 | 60 | 1:60 |
| m4b | paired | C | SP:MV_Periodic:k2:clean | 2 | Clean | 1 | 20 | 60 | 40 | 6 | 60 | 4:60 |
| m4b | paired | C | SP:MV_Periodic:k2:noisy | 2 | Noisy | 2 | 20 | 2 | 41 | 6 | 2 | 1:2 |
| m5 | G5.3a | native_k | W1:T1_Affine:k4:clean | 4 | Clean | 0 | 20 | 20 | 0 | 16 | 20 | 2:20 |
| m5 | G5.3a | native_k | W1:T1_Affine:k8:clean | 8 | Clean | 0 | 20 | 20 | 0 | 256 | 20 | 2:20 |
| m5 | G5.3a | native_k | W1:T2_DelayedAffine:k8:clean | 8 | Clean | 1 | 20 | 20 | 0 | 384 | 20 | 2:20 |
| m5 | G5.3b | binary_match_mismatch | G53b:T1_Affine:k4:clean | 4 | Clean | 0 | 20 | 20 | 0 | 16 | 20 | 4:20 |
| m5 | G5.3b | binary_match_mismatch | G53b:T1_Affine:k4:coupled_noisy | 4 | Noisy | 0 | 20 | 1 | 60 | 16 | 1 | 7:1 |
| m5 | G5.3b | binary_match_mismatch | G53b:T2_MultiView:k4:clean | 4 | Clean | 1 | 20 | 20 | 0 | 16 | 20 | 4:20 |
| m5 | G5.3b | graded_residual | G53b:T1_Affine:k4:clean | 4 | Clean | 0 | 20 | 20 | 0 | 16 | 20 | 2:20 |
| m5 | G5.3b | graded_residual | G53b:T1_Affine:k8:clean | 8 | Clean | 0 | 20 | 20 | 0 | 256 | 20 | 2:20 |
| m5 | G5.3b | graded_residual | G53b:T2_DelayedAffine:k8:clean | 8 | Clean | 1 | 20 | 20 | 0 | 384 | 20 | 2:20 |
| m5 | G5.3b | graded_residual | G53b:T2_MultiView:k4:coupled_noisy | 4 | Noisy | 0 | 20 | 5 | 29 | 16 | 5 | 2:5 |
| m5 | G5.3b | graded_residual | G53b:T2_MultiView:k4:coupled_noisy | 4 | Noisy | 1 | 20 | 1 | 67 | 16 | 1 | 2:1 |
| m5 | G5.3b | graded_residual | G53b:T2_MultiView:k8:clean | 8 | Clean | 0 | 20 | 20 | 0 | 256 | 20 | 2:20 |
| m5 | G5.3b | graded_residual | G53b:T2_MultiView:k8:clean | 8 | Clean | 1 | 20 | 20 | 0 | 256 | 20 | 2:20 |
| m5 | G5.5 | heterogeneous_w2 | W2:ext_coupling:k1_k4:clean | 4 | Clean | 1 | 20 | 20 | 0 | 16 | 20 | 2:20 |
| m5 | G5.5 | heterogeneous_w2 | W2:ext_coupling:k2_k8:clean | 8 | Clean | 1 | 20 | 20 | 0 | 256 | 20 | 2:20 |
| m5 | G5.5 | heterogeneous_w2 | W2:mixed_bank:k1_k4:clean | 4 | Clean | 1 | 20 | 20 | 0 | 16 | 20 | 2:20 |
| m5 | G5.5 | heterogeneous_w2 | W2:mixed_bank:k2_k8:clean | 8 | Clean | 1 | 20 | 20 | 0 | 256 | 20 | 2:20 |
| m5 | G5.5 | heterogeneous_w2 | W2:trunc_coupling:k1_k4:clean | 4 | Clean | 0 | 20 | 20 | 0 | 16 | 20 | 2:20 |
| m5 | G5.5 | heterogeneous_w2 | W2:trunc_coupling:k2_k4:clean | 4 | Clean | 0 | 20 | 20 | 0 | 16 | 20 | 2:20 |
| m5 | G5.5 | heterogeneous_w2 | W2:trunc_coupling:k2_k8:clean | 8 | Clean | 0 | 20 | 20 | 0 | 256 | 20 | 2:20 |
| m5 | G5.5 | homogeneous_k_hi | W2:ext_coupling:k1_k4:clean | 4 | Clean | 1 | 20 | 20 | 0 | 16 | 20 | 2:20 |
| m5 | G5.5 | homogeneous_k_hi | W2:ext_coupling:k2_k8:clean | 8 | Clean | 1 | 20 | 20 | 0 | 256 | 20 | 2:20 |
| m5 | G5.5 | homogeneous_k_hi | W2:mixed_bank:k1_k4:clean | 4 | Clean | 1 | 20 | 40 | 0 | 16 | 40 | 2:40 |
| m5 | G5.5 | homogeneous_k_hi | W2:mixed_bank:k2_k8:clean | 8 | Clean | 1 | 20 | 20 | 0 | 256 | 20 | 2:20 |
| m5 | G5.5 | homogeneous_k_hi | W2:trunc_coupling:k1_k4:clean | 4 | Clean | 0 | 20 | 20 | 0 | 16 | 20 | 2:20 |
| m5 | G5.5 | homogeneous_k_hi | W2:trunc_coupling:k2_k4:clean | 4 | Clean | 0 | 20 | 20 | 0 | 16 | 20 | 2:20 |
| m5 | G5.5 | homogeneous_k_hi | W2:trunc_coupling:k2_k4:coupled_noisy | 4 | Noisy | 0 | 20 | 8 | 75 | 16 | 8 | 2:8 |
| m5 | G5.5 | homogeneous_k_hi | W2:trunc_coupling:k2_k8:clean | 8 | Clean | 0 | 20 | 20 | 0 | 256 | 20 | 2:20 |
| m5 | K8Audit | k8_audit | K8Audit:T1_Affine:k8:clean | 8 | Clean | 0 | 20 | 20 | 0 | 256 | 20 | 2:20 |
| m5 | K8Audit | k8_audit | K8Audit:T2_MultiView:k8:clean | 8 | Clean | 0 | 20 | 20 | 0 | 256 | 20 | 2:20 |
| m5 | K8Audit | k8_audit | K8Audit:T2_MultiView:k8:clean | 8 | Clean | 1 | 20 | 20 | 0 | 256 | 20 | 2:20 |
| m6 | census | I | C2 | 2 | clean | 2 | 20 | 40 | 40 | 127 | 40 | 2:40 |
| m6 | census | I | C2 | 4 | clean | 2 | 20 | 20 | 20 | 127 | 20 | 2:20 |
| m6 | census | I | C3 | 2 | noisy_q0.01 | 2 | 20 | 8 | 37 | 127 | 8 | 1:8 |
| m6 | census | I | C3 | 2 | noisy_q0.025 | 2 | 20 | 5 | 23 | 127 | 5 | 1:5 |
| m6 | census | I-Rand | C2 | 2 | clean | 2 | 20 | 6 | 29 | 127 | 6 | 2:6 |
| m6 | census | I-Rand | C2 | 2 | noisy_q0.01 | 2 | 20 | 4 | 44 | 127 | 4 | 1:3 2:1 |
| m6 | census | I-Rand | C2 | 2 | noisy_q0.025 | 2 | 20 | 3 | 21 | 127 | 3 | 1:3 |
| m6 | census | I-Rand | C2 | 4 | clean | 2 | 20 | 14 | 20 | 127 | 14 | 2:14 |
| m6 | census | I-Rand | C3 | 2 | noisy_q0.01 | 2 | 20 | 6 | 37 | 127 | 6 | 1:6 |
| m6 | census | I-Rand | C3 | 2 | noisy_q0.025 | 2 | 20 | 5 | 22 | 127 | 5 | 1:5 |
| m6 | passive | P-S(S-A) | C2 | 2 | noisy_q0.01 | 2 | 20 | 8 | 39 | 127 | 8 | 1:8 |
| m6 | passive | P-S(S-A) | C2 | 2 | noisy_q0.025 | 2 | 20 | 5 | 21 | 127 | 5 | 1:5 |
| m6 | passive | P-S(S-A) | C3 | 2 | noisy_q0.01 | 2 | 20 | 8 | 39 | 127 | 8 | 1:8 |
| m6 | passive | P-S(S-A) | C3 | 2 | noisy_q0.025 | 2 | 20 | 5 | 21 | 127 | 5 | 1:5 |
| m6 | passive | P-S(S-B) | C2 | 2 | noisy_q0.01 | 2 | 20 | 8 | 34 | 127 | 8 | 1:8 |
| m6 | passive | P-S(S-B) | C2 | 2 | noisy_q0.025 | 2 | 20 | 5 | 16 | 127 | 5 | 1:5 |
| m6 | passive | P-S(S-B) | C3 | 2 | noisy_q0.01 | 2 | 20 | 8 | 34 | 127 | 8 | 1:8 |
| m6 | passive | P-S(S-B) | C3 | 2 | noisy_q0.025 | 2 | 20 | 5 | 16 | 127 | 5 | 1:5 |
| m6 | passive | P-W | C2 | 2 | noisy_q0.01 | 2 | 20 | 8 | 43 | 127 | 8 | 1:8 |
| m6 | passive | P-W | C2 | 2 | noisy_q0.025 | 2 | 20 | 5 | 23 | 127 | 5 | 1:5 |
| m6 | passive | P-W | C3 | 2 | noisy_q0.01 | 2 | 20 | 8 | 43 | 127 | 8 | 1:8 |
| m6 | passive | P-W | C3 | 2 | noisy_q0.025 | 2 | 20 | 5 | 23 | 127 | 5 | 1:5 |
| m6 | passive | X-O | C2 | 2 | clean | 2 | 20 | 38 | 39 | 127 | 38 | 2:38 |
| m6 | passive | X-O | C2 | 4 | clean | 2 | 20 | 13 | 20 | 127 | 13 | 2:13 |
| m6 | passive | X-U | C2 | 2 | clean | 2 | 20 | 38 | 39 | 127 | 38 | 2:38 |
| m6 | passive | X-U | C2 | 4 | clean | 2 | 20 | 13 | 20 | 127 | 13 | 2:13 |
| m6 | passive | X-U | C3 | 2 | clean | 2 | 20 | 41 | 20 | 127 | 41 | 1:41 |
| m6 | passive | X-U | C3 | 2 | noisy_q0.01 | 2 | 20 | 2 | 20 | 127 | 2 | 3:2 |
| m6 | passive | X-U | C3 | 2 | noisy_q0.025 | 2 | 20 | 3 | 26 | 127 | 3 | 1:3 |
| m6 | passive | X-U | C3 | 4 | clean | 2 | 20 | 33 | 0 | 127 | 33 | 1:33 |
| m6 | promotion | S-A/I | C2 | 2 | clean | 2 | 20 | 40 | 40 | 127 | 40 | 2:40 |
| m6 | promotion | S-A/I | C2 | 4 | clean | 2 | 20 | 20 | 20 | 127 | 20 | 2:20 |
| m6 | promotion | S-A/P-S(S-A) | C2 | 2 | noisy_q0.01 | 2 | 20 | 8 | 39 | 127 | 8 | 1:8 |
| m6 | promotion | S-A/P-S(S-A) | C2 | 2 | noisy_q0.025 | 2 | 20 | 5 | 21 | 127 | 5 | 1:5 |
| m6 | promotion | S-B/I | C2 | 2 | clean | 2 | 20 | 40 | 40 | 127 | 40 | 2:40 |
| m6 | promotion | S-B/I | C2 | 4 | clean | 2 | 20 | 20 | 20 | 127 | 20 | 2:20 |
| m6 | promotion | S-B/P-S(S-B) | C2 | 2 | noisy_q0.01 | 2 | 20 | 8 | 34 | 127 | 8 | 1:8 |
| m6 | promotion | S-B/P-S(S-B) | C2 | 2 | noisy_q0.025 | 2 | 20 | 5 | 16 | 127 | 5 | 1:5 |
