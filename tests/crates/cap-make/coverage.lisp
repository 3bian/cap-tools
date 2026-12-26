;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(coverage cap-make
  (codes "tables/codes.lisp" B)
  (covers code "B001" "project.rs" a_file_in_another_format)
  (covers code "B002" "project.rs" remaining_b_codes_are_reported)
  (covers code "B003" "project.rs" misspelt_key)
  (covers code "B004" "project.rs" missing_required_key)
  (covers code "B005" "project.rs" stack_size_not_a_multiple_of_16)
  (covers code "B006" "project.rs" remaining_b_codes_are_reported)
  (covers code "B007" "project.rs" inheritance_cycle)
  (covers code "B008" "project.rs" undefined_compartment)
  (covers code "B009" "project.rs" remaining_b_codes_are_reported)
  (covers code "B010" "project.rs" remaining_b_codes_are_reported)
  (covers code "B011" "project.rs" remaining_b_codes_are_reported)
  (covers code "B013" "project.rs" remaining_b_codes_are_reported)
  (covers code "B014" "project.rs" remaining_b_codes_are_reported)
  (covers code "B015" "project.rs" remaining_b_codes_are_reported))
