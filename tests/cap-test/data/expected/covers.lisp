;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(relation test_covers [package sym, kind sym, item str, covered u64, test str])
(facts test_covers
  [sample grammar "tiny:start/1" 1 "generated/grammar.lisp"]
  [sample grammar "tiny:start/1.1" 1 "generated/grammar.lisp"]
  [sample grammar "tiny:item/1" 1 "generated/grammar.lisp"]
  [sample grammar "tiny:item/2" 1 "generated/grammar.lisp"]
  [sample grammar "tiny:item/3" 1 "generated/grammar.lisp"]
  [sample grammar "tiny:name/1" 1 "generated/grammar.lisp"]
  [sample grammar "tiny:name/1.1" 1 "generated/grammar.lisp"]
  [sample opcode "rv_i::addi" 1 "generated/opcode.lisp"]
  [sample opcode "rv_c::c.addi" 1 "generated/opcode.lisp"]
  [sample opcode "rv_c::c.jt" 1 "generated/opcode.lisp"]
  [sample opcode "rv_f::beq" 1 "generated/opcode.lisp"]
  [sample opcode "rv_f::fsqrt.s" 1 "generated/opcode.lisp"]
  [sample rule "and-not-zbb" 1 "generated/rule.lisp"]
  [sample rule "and-base" 1 "generated/rule.lisp"]
  [sample rule "shift-add-zba" 1 "generated/rule.lisp"]
  [sample rule "add-i32-v" 1 "generated/rule.lisp"]
  [sample relocation "BRANCH" 1 "generated/relocation.lisp"]
  [sample relocation "RELATIVE" 1 "generated/relocation.lisp"]
  [sample relocation "RELAX" 1 "generated/relocation.lisp"]
  [sample flag "cap-query unknown-flag" 1 "generated/flag.lisp"]
  [sample flag "cap-query --source" 1 "generated/flag.lisp"]
  [sample flag "cap-query --fix" 1 "generated/flag.lisp"]
  [sample code "Q001" 1 "main.rs::hand_cover"])
