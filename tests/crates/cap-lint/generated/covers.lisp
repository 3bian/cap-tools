;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(relation test_covers [package sym, kind sym, item str, covered u64, test str])
(facts test_covers
  [cap-lint code "W001" 1 "lint.rs::every_rule_fires_and_stays_quiet"]
  [cap-lint code "W002" 1 "lint.rs::every_rule_fires_and_stays_quiet"]
  [cap-lint code "W003" 1 "lint.rs::every_rule_fires_and_stays_quiet"]
  [cap-lint code "W004" 1 "lint.rs::checks_errors_pass_through_with_their_codes"]
  [cap-lint code "W005" 1 "lint.rs::every_rule_fires_and_stays_quiet"]
  [cap-lint code "W006" 1 "lint.rs::every_rule_fires_and_stays_quiet"]
  [cap-lint code "W007" 1 "lint.rs::every_rule_fires_and_stays_quiet"]
  [cap-lint code "W008" 1 "lint.rs::every_rule_fires_and_stays_quiet"]
  [cap-lint code "W009" 1 "lint.rs::checks_errors_pass_through_with_their_codes"]
  [cap-lint code "W010" 1 "lint.rs::checks_errors_pass_through_with_their_codes"]
  [cap-lint code "W011" 1 "lint.rs::every_rule_fires_and_stays_quiet"]
  [cap-lint code "W012" 1 "lint.rs::every_rule_fires_and_stays_quiet"]
  [cap-lint code "W013" 1 "lint.rs::every_rule_fires_and_stays_quiet"]
  [cap-lint code "W014" 1 "lint.rs::every_rule_fires_and_stays_quiet"]
  [cap-lint code "W015" 1 "lint.rs::every_rule_fires_and_stays_quiet"]
  [cap-lint code "W016" 1 "lint.rs::base_rust_agrees_with_the_workspace_lint"])
