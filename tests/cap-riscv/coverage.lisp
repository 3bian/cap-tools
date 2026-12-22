;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(coverage cap-riscv
  (codes "tables/codes.lisp" S)
  (covers code "S001" "machine.rs" a_program_outside_ram_is_refused)
  (covers code "S002" "bridge.rs" i2c_targets_come_from_the_channel)
  (covers code "S003" "protocol.rs" malformed_lines_are_refused)
  (covers code "S004" "machine.rs" simulator_error_codes_match_register))
