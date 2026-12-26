;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(relation test_covers [package sym, kind sym, item str, covered u64, test str])
(facts test_covers
  [cap-prove code "V001" 1 "main.rs::unprovable_contract_emits_v001_and_structured_goal"]
  [cap-prove code "V002" 1 "main.rs::tier2_manual_proof_discharges_and_forged_proof_gives_v002"]
  [cap-prove code "V003" 1 "main.rs::tier3_rv64i_validates_real_compiled_object_and_catches_tampering"]
  [cap-prove code "V004" 1 "main.rs::recursive_total_function_checks_decreases_and_missing_gives_v004"])
