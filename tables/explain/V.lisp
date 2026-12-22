;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(explain V001
  "cap-prove could not automatically discharge a verification condition from the function's preconditions, type bounds, and body. The open goal is printed so you can strengthen `:pre`, fix the implementation, or supply a Tier 2 proof certificate via `--proofs`.")
(explain V002
  "A proof certificate was rejected by the trusted cap-kernel checker: for example, a Farkas weight was negative or did not cancel all variables to a contradiction, a rule did not match the goal, or an axiom was used without `--allow-axioms`.")
(explain V003
  "The RV64I machine code in the ELF object file did not refine the checked Cap LISP specification: for example, a return value differed, a trap was reachable, or the stack pointer or a callee-saved register was not preserved.")
(explain V004
  "A verification contract (`:pre`, `:post`, `:total`, `:decreases`) is malformed, or a recursive `:total` function is missing a `:decreases` termination measure.")
