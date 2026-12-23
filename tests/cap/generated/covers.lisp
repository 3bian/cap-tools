;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(relation test_covers [package sym, kind sym, item str, covered u64, test str])
(facts test_covers
  [cap code "W001" 1 "lint.rs::every_rule_fires_and_stays_quiet"]
  [cap code "W002" 1 "lint.rs::every_rule_fires_and_stays_quiet"]
  [cap code "W003" 1 "lint.rs::every_rule_fires_and_stays_quiet"]
  [cap code "W004" 1 "lint.rs::checks_errors_pass_through_with_their_codes"]
  [cap code "W005" 1 "lint.rs::every_rule_fires_and_stays_quiet"]
  [cap code "W006" 1 "lint.rs::every_rule_fires_and_stays_quiet"]
  [cap code "W007" 1 "lint.rs::every_rule_fires_and_stays_quiet"]
  [cap code "W008" 1 "lint.rs::every_rule_fires_and_stays_quiet"]
  [cap code "W009" 1 "lint.rs::checks_errors_pass_through_with_their_codes"]
  [cap code "W010" 1 "lint.rs::checks_errors_pass_through_with_their_codes"]
  [cap code "W011" 1 "lint.rs::every_rule_fires_and_stays_quiet"]
  [cap code "W012" 1 "lint.rs::every_rule_fires_and_stays_quiet"]
  [cap code "W013" 1 "lint.rs::every_rule_fires_and_stays_quiet"]
  [cap code "W014" 1 "lint.rs::every_rule_fires_and_stays_quiet"]
  [cap code "W015" 1 "lint.rs::every_rule_fires_and_stays_quiet"]
  [cap code "W016" 1 "lint.rs::base_rust_agrees_with_the_workspace_lint"]
  [cap code "P001" 1 "policy.rs::p001_vacuous_postconditions"]
  [cap code "P002" 1 "policy.rs::p002_unsatisfiable_preconditions"]
  [cap code "P003" 1 "policy.rs::p003_proof_axioms"]
  [cap code "P004" 1 "policy.rs::p004_unsafe_blocks_and_level_overrides"]
  [cap code "P005" 1 "policy.rs::p005_extern_asm_and_assembly_sources"]
  [cap code "P006" 1 "policy.rs::p006_entry_requires_contracts"]
  [cap code "P007" 1 "policy.rs::p007_contracted_defn_requires_theorem"]
  [cap code "P008" 1 "policy.rs::p008_theorem_without_rv64_refines"]
  [cap code "P009" 1 "policy.rs::p009_entry_raw_pointer_requires_bounds"]
  [cap code "P010" 1 "policy.rs::p010_compartment_mmio_and_shared_objects"]
  [cap code "P011" 1 "policy.rs::p011_unsafe_region_budget"]
  [cap code "P012" 1 "policy.rs::p012_custom_policy_rules"])
