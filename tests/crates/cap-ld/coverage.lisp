;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(coverage cap-ld
  (relocations "tables/relocations.lisp")
  (codes "tables/codes.lisp" K)
  (covers code "K001" "load.rs" undefined_symbol_is_k001)
  (covers code "K002" "load.rs" duplicate_main_names_both_objects)
  (covers code "K003" "layout.rs" overlapping_section_start_is_k003)
  (covers code "K004" "load.rs" rv32_with_rv64_is_k004_naming_both)
  (covers code "K005" "relocations.rs" unknown_and_dynamic_types_are_k005)
  (covers code "K006" "layout.rs" missing_entry_is_k006_or_k001_when_named)
  (covers code "K007" "capability.rs" a_read_only_capability_relocation_flags_its_entry)
  (list output (items static relocatable raw pie shared))
  (covers output "static" "kinds.rs" static_executable_has_no_dynamic_parts)
  (covers output "relocatable" "kinds.rs" partial_link_is_equivalent)
  (covers output "raw" "kinds.rs" raw_image_is_the_loadable_bytes)
  (covers output "pie" "kinds.rs" pie_is_position_independent)
  (covers output "shared" "kinds.rs" shared_symbolic_exports_globals))
