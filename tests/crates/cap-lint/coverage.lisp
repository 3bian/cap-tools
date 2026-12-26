;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(coverage cap-lint
  (codes "tables/codes.lisp" W
    (except W017 W018 W019 W020 W021 W022 W030 W031 W032 W033 W034 W035 W036))
  (covers code "W001" "lint.rs" every_rule_fires_and_stays_quiet)
  (covers code "W002" "lint.rs" every_rule_fires_and_stays_quiet)
  (covers code "W003" "lint.rs" every_rule_fires_and_stays_quiet)
  (covers code "W004" "lint.rs" checks_errors_pass_through_with_their_codes)
  (covers code "W005" "lint.rs" every_rule_fires_and_stays_quiet)
  (covers code "W006" "lint.rs" every_rule_fires_and_stays_quiet)
  (covers code "W007" "lint.rs" every_rule_fires_and_stays_quiet)
  (covers code "W008" "lint.rs" every_rule_fires_and_stays_quiet)
  (covers code "W009" "lint.rs" checks_errors_pass_through_with_their_codes)
  (covers code "W010" "lint.rs" checks_errors_pass_through_with_their_codes)
  (covers code "W011" "lint.rs" every_rule_fires_and_stays_quiet)
  (covers code "W012" "lint.rs" every_rule_fires_and_stays_quiet)
  (covers code "W013" "lint.rs" every_rule_fires_and_stays_quiet)
  (covers code "W014" "lint.rs" every_rule_fires_and_stays_quiet)
  (covers code "W015" "lint.rs" every_rule_fires_and_stays_quiet)
  (covers code "W016" "lint.rs" base_rust_agrees_with_the_workspace_lint))
