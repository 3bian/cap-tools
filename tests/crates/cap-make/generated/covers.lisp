;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(relation test_covers [package sym, kind sym, item str, covered u64, test str])
(facts test_covers
  [cap-make code "B001" 1 "project.rs::a_file_in_another_format"]
  [cap-make code "B002" 1 "project.rs::remaining_b_codes_are_reported"]
  [cap-make code "B003" 1 "project.rs::misspelt_key"]
  [cap-make code "B004" 1 "project.rs::missing_required_key"]
  [cap-make code "B005" 1 "project.rs::stack_size_not_a_multiple_of_16"]
  [cap-make code "B006" 1 "project.rs::remaining_b_codes_are_reported"]
  [cap-make code "B007" 1 "project.rs::inheritance_cycle"]
  [cap-make code "B008" 1 "project.rs::undefined_compartment"]
  [cap-make code "B009" 1 "project.rs::remaining_b_codes_are_reported"]
  [cap-make code "B010" 1 "project.rs::remaining_b_codes_are_reported"]
  [cap-make code "B011" 1 "project.rs::remaining_b_codes_are_reported"]
  [cap-make code "B013" 1 "project.rs::remaining_b_codes_are_reported"]
  [cap-make code "B014" 1 "project.rs::remaining_b_codes_are_reported"]
  [cap-make code "B015" 1 "project.rs::remaining_b_codes_are_reported"])
