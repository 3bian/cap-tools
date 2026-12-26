;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(relation test_covers [package sym, kind sym, item str, covered u64, test str])
(facts test_covers
  [cap-policy code "P001" 1 "main.rs::p001_vacuous_postconditions"]
  [cap-policy code "P002" 1 "main.rs::p002_unsatisfiable_preconditions"]
  [cap-policy code "P003" 1 "main.rs::p003_proof_axioms"]
  [cap-policy code "P004" 1 "main.rs::p004_unsafe_blocks_and_level_overrides"]
  [cap-policy code "P005" 1 "main.rs::p005_extern_asm_and_assembly_sources"]
  [cap-policy code "P006" 1 "main.rs::p006_entry_requires_contracts"]
  [cap-policy code "P007" 1 "main.rs::p007_contracted_defn_requires_theorem"]
  [cap-policy code "P008" 1 "main.rs::p008_theorem_without_rv64_refines"]
  [cap-policy code "P009" 1 "main.rs::p009_entry_raw_pointer_requires_bounds"]
  [cap-policy code "P010" 1 "main.rs::p010_compartment_mmio_and_shared_objects"]
  [cap-policy code "P011" 1 "main.rs::p011_unsafe_region_budget"]
  [cap-policy code "P012" 1 "main.rs::p012_custom_policy_rules"])
