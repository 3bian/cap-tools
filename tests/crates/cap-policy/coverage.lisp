;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(coverage cap-policy
  (codes "tables/codes.lisp" P)
  (covers code "P001" "main.rs" p001_vacuous_postconditions)
  (covers code "P002" "main.rs" p002_unsatisfiable_preconditions)
  (covers code "P003" "main.rs" p003_proof_axioms)
  (covers code "P004" "main.rs" p004_unsafe_blocks_and_level_overrides)
  (covers code "P005" "main.rs" p005_extern_asm_and_assembly_sources)
  (covers code "P006" "main.rs" p006_entry_requires_contracts)
  (covers code "P007" "main.rs" p007_contracted_defn_requires_theorem)
  (covers code "P008" "main.rs" p008_theorem_without_rv64_refines)
  (covers code "P009" "main.rs" p009_entry_raw_pointer_requires_bounds)
  (covers code "P010" "main.rs" p010_compartment_mmio_and_shared_objects)
  (covers code "P011" "main.rs" p011_unsafe_region_budget)
  (covers code "P012" "main.rs" p012_custom_policy_rules))
