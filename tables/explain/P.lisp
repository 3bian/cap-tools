;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(explain P001
  "A function's `:post` contract is a syntactic tautology such as `true`, `(= x x)`, or `(or true ...)`. A vacuous postcondition is trivially provable without constraining the function's behavior; strengthen `:post` to state a meaningful guarantee.")
(explain P002
  "A function's `:pre` contract is unsatisfiable, either syntactically (`false`, `(and false ...)`, `(= 0 1)`) or semantically (proven contradictory by the cap-prove solver). Because false implies anything, any `:post` would be vacuously provable.")
(explain P003
  "A proof certificate uses an unchecked `(axiom ...)` step, or a manifest/facts file enables `--allow-axioms`. Replace axioms with verified proof steps or explicitly allow P003 when auditing trusted assumptions.")
(explain P004
  "A safety check was suppressed via `(unsafe {:ignore ...})` in Cap LISP or via `--ignore-temporal` / `--ignore-spatial` flags in a build manifest or facts stream. Remove the suppression or supply a proof so safety holds without ignoring checks.")
(explain P005
  "Code crosses an unverified FFI or assembly boundary: `(extern ...)`, `(asm ...)`, `(asm-global ...)`, or a `.S`/`.s` assembly source in a project manifest. Audit the boundary and provide verified wrappers or contracts.")
(explain P006
  "A compartment entry point (`:entry true`) has neither `:pre` nor `:post` verification contracts. Entry points form a trust boundary and should declare explicit preconditions and postconditions.")
(explain P007
  "A function declares `:pre` or `:post` contracts, but the supplied `.proof.lisp` or `.facts` artifacts contain no passing theorem or verdict for it (or report a failing verdict). Run `cap prove` to produce and check its proof certificate.")
(explain P008
  "A contracted function has a LISP-level theorem in `.proof.lisp`, but lacks a matching `rv64-refines` ELF translation-validation theorem. Validate the compiled object file with `cap prove` so machine code matches the specification.")
(explain P009
  "A compartment entry point (`:entry true`) takes a raw `(ptr T)` parameter without `:counted-by` bounds metadata and without constraining that parameter in `:pre`. Bound the pointer or use a checked `lease` parameter.")
(explain P010
  "A CHERIoT compartment in `project.lisp` requests over-broad authority: ambient malloc (missing `-DCHERIOT_NO_AMBIENT_MALLOC`), raw `:mmio`/`:devices` access, or writable `:shared-objects`. Restrict compartment privileges to least authority.")
(explain P011
  "The count of `unsafe_region` facts exceeds the `:unsafe-regions` budget declared in `project.lisp`. Eliminate unexpected unsafe regions or update the audited budget.")
(explain P012
  "A function or module violated a project-specific `(policy ...)` rule loaded via `--rules`. Inspect the rule's `:require`, `:forbid`, and `:max-unsafe` clauses and bring the target into compliance.")
