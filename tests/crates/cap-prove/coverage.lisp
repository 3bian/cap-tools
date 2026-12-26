;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(coverage cap-prove
  (codes "tables/codes.lisp" V)
  (covers code "V001" "main.rs" unprovable_contract_emits_v001_and_structured_goal)
  (covers code "V002" "main.rs" tier2_manual_proof_discharges_and_forged_proof_gives_v002)
  (covers code "V003" "main.rs" tier3_rv64i_validates_real_compiled_object_and_catches_tampering)
  (covers code "V004" "main.rs" recursive_total_function_checks_decreases_and_missing_gives_v004))
