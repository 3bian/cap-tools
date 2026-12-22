;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(explain W001
  "unused-binding (clj-kondo's rule, default :warning): a parameter or a `let` binding that nothing reads. Remove it, or start its name with `_` to say it is unused on purpose.")
(explain W002
  "unused-private-var (clj-kondo's rule, default :warning): a function marked `{:private true}`, so private to its module, that nothing in the file calls. Remove it, or call it.")
(explain W003
  "unused-import (clj-kondo's rule, default :warning): a name in `(import module [names...])` that no other symbol of the file spells. Remove it from the list.")
(explain W004
  "unresolved-symbol (clj-kondo's rule). In Cap a name with no declaration is a compile error, `cap-lisp check`'s E003, not a lint finding: `cap lint` shows check's E003 as it is, and no level turns it off (`--lint unresolved-symbol=` takes only `error`). This code is never reported; see `cap explain E003`.")
(explain W005
  "shadowed-var (clj-kondo's rule, default :off): a parameter or local binding with the name of a top-level function, global or constant, which it hides inside its scope. Rename one of them.")
(explain W006
  "redundant-let (clj-kondo's rule, default :warning): a `let` whose only body form is another `let`. Merge the two bindings vectors into one.")
(explain W007
  "redundant-do (clj-kondo's rule for `do`, which is Cap's `begin`; default :warning): a `begin` that already stands in a body (of `defn`, `let`, `begin`, `loop`, `unsafe`, or a `while` after its condition), or that holds only one form. Write its forms without it.")
(explain W008
  "missing-else-branch (clj-kondo's rule, default :warning): an `if` with a condition and a then branch but no else branch. Give an else branch, such as `unit`, or set the rule's level to `:off` for code where a one-armed `if` is the style (converted C often is).")
(explain W009
  "invalid-arity (clj-kondo's rule). In Cap a call with the wrong number of arguments is a compile error, `cap-lisp check`'s E005, not a lint finding: `cap lint` shows check's E005 as it is, and no level turns it off. This code is never reported; see `cap explain E005`.")
(explain W010
  "type-mismatch (clj-kondo's rule). In Cap a type mismatch is a compile error, `cap-lisp check`'s E005, not a lint finding: `cap lint` shows check's E005 as it is, and no level turns it off. This code is never reported; see `cap explain E005`.")
(explain W011
  "loop-without-recur (clj-kondo's rule, default :warning). Cap has no `recur`: a `loop` repeats until a `break` or `return`. The rule finds a `loop` that cannot repeat: a `break` or `return` stands directly in its body and no `continue` is inside it, so its body runs once. Write the body without the `loop`.")
(explain W012
  "inline-def (clj-kondo's rule, default :warning): a top-level form, such as `defn` or `def`, written inside another form. Move it to the top level (`cond-expand` clauses may hold top-level forms).")
(explain W013
  "misplaced-docstring (clj-kondo's rule, default :warning): a string in a `defn`'s body with more forms after it, as if it were documentation. Cap's documentation is the `{:doc \"...\"}` attribute.")
(explain W014
  "redundant-call (clj-kondo's rule, default :info): a call that returns its argument. In Cap, `(cast T e)` where `e` already has type `T`. Write `e`.")
(explain W015
  "old-shape (Cap's own rule, default :warning): a form still in the shape before the syntax change of task 7.16, which `cap-lisp check` refuses with E002. With `--message-format lisp`, the finding's fix writes the new shape, as `cap query --source FILE --fix DIAGNOSTICS` applies: `[x T, ...]` for parameter lists, `[x e, ...]` for bindings, `{:k v, ...}` for attribute lists (an empty one goes).")
(explain W016
  "base-rust (Cap's own rule, default :error): a construct outside base Rust (draft section 11.4, design D2) in a Rust source, such as a generic, a closure, a trait, `Vec` or an iterator method. `cap lint --rust FILES` reports them, as the workspace lint does; `crates/cap-common/src/system/`, the std shim, is skipped.")
(explain W017
  "cpp-uncovered (cap-lang-cc's own, a warning of the C++ parse pass): a C++ form converted without its body, such as a variadic template's generic form, written `(template f {:kind :function, :uncovered \"parameter packs\"} [...])` until Cap LISP has a form for what its body uses. Its instances are converted in full; the export writes the template as a comment, so the C++ it writes does not compile again until the body is covered (add-cap-cpp-rtos 9.4). Also a declaration in a header (never the file imported) that the converter does not cover, left out: in C++ (the parse pass) a class, member, template or function, and in C (the type pass) a type, a prototype or a `static` function, such as compiler-rt's `long double` typedefs and helpers. In Rust (cap-lang-rustc), rustc's runtime hooks, which Cap does not use: a `#[panic_handler]` function (a Cap panic traps), a `#[global_allocator]` static and its type's `GlobalAlloc` implementation (Cap has no `alloc` crate). Only what can matter at a use is left out, and a use of it is X005 there, so leaving it out never changes what a program does.")
(explain W018
  "stray-origin-note (a warning of the importers): an origin note, `/* cap:origin rust shr.mask */`, that no form follows. An exporter writes the note just before the parenthesised expression it lowered, and an importer reads it back as that form's `^{:origin ...}` metadata (add-cap-cpp-rtos 10.4). A note anywhere else, such as before a name, a call or an item, is dropped. A comment is the user's text, so this is a warning, not an error. Move the note to just before the parenthesised expression, or remove it.")
(explain W019
  "signature-cycle (a warning of cap-infer, in `cap-lang-cc import`): the first reading of inference works out a function's signature where it stands, and at its end works out again, callees first, each function that calls one defined after it (C++'s in-class members). A function met again in a cycle of such calls (f calls g, defined later, which calls f) keeps the signature it had, worked out without its callee's, so calls of it may stay unproven (X004). A function calling itself is no cycle (add-cap-cpp-rtos round 22).")
(explain W020
  "capability-bounds (a warning of cap-infer, in `cap-lang-cc import`): an element access through a pointer member of a record with no `{:counted-by ...}`, such as the buffer of a std::span, std::vector or std::basic_string, is not proven in bounds statically. On a CHERI target every pointer is a bounded capability, so the hardware (or, with `-softcaps`, the software) checks the access and traps when it is out of bounds; there the access is accepted, inference writes `{:bounds :capability}` on the field to say so, and the function's spatial verdict is `:capability`, not proven. On this target nothing checks it, so it is reported, as a warning, and the function's spatial verdict is `:unproven`. Static proof stays for member arrays (std::array) and pointers with `{:counted-by ...}`; give the field one where the record holds its length, or build for CHERIoT.")

(explain W021
  "unproven-initializes (a warning of `cap-lisp check`): a function whose parameter is `{:initializes true}` writes part of what it points to only where the check cannot tell that all of it is written, such as a loop over an array member, an element at an index not known, or a `memset` or `memcpy` whose size is not a constant covering the whole. It is neither proven nor an error: the attribute is not checked here. A part not written at all is L010; a callee's own `{:initializes true}`, and a `memset`/`memcpy` of the whole (its contract's `:writes`), count as writing it.")

(explain W022
  "capability-lifetime (a warning of cap-infer, in `cap-lang-cc import`): an access through a pointer member of a record that is not `{:owned true}`, such as the buffer of a std::span, std::vector or std::basic_string, reaches memory inference cannot prove alive: the record does not own it, and nothing tells inference who does. On CHERIoT, whose heap revocation clears a capability to freed memory when it is next loaded, a pointer to freed memory is caught at run time, in hardware and with CHERIoT in software (`rv32...-softcaps`), whose run time keeps every freed range; there the access is accepted and the function's temporal verdict is `:capability`, not proven. RVY has no revocation, and RVY in software (`rv64...-softcaps`) does not read the freed ranges, so on those targets, as on a target without capabilities, nothing checks it: it is reported, as a warning, and the function's temporal verdict is `:unproven`. Inference writes `{:lifetime :capability}` on the field on every target, to say what the access relies on. Give the field `{:owned true}` where the record owns what it points to, or build for CHERIoT.")

(explain W030
  "raii-conditional-leak (a warning of cap-infer): a resource acquired by an allocator or contracted acquire function is released on some paths (or none) and leaks on another exit path (such as an early return or unwind edge). Promote the binding to `(own T)` with a destructor or add an explicit `(drop ...)` on the leaking path.")

(explain W031
  "raii-escaping-owner (a warning of cap-infer): an acquired resource escapes into a global, an unannotated container field, or a callee with no ownership contract, so RAII teardown cannot be inferred. Mark the receiving field `{:owned true}` or supply an ownership contract.")

(explain W032
  "raii-allocator-mismatch (a warning of cap-infer): a resource acquired by one allocator or handle family (e.g. `malloc` vs `operator new` vs `fopen`) is released by a mismatched release function. Match the release call to the allocator's `:releases` contract.")

(explain W033
  "raii-longjmp-bypass (a warning of cap-infer): a `longjmp` may unwind past a scope holding live RAII owners or acquired resources without invoking their destructors. Release resources before `longjmp` or use structured control flow / exceptions.")

(explain W034
  "raii-unknown-destructor (a warning of cap-infer): a record or handle holding an acquired resource has no deterministic `{:destructor f}` or `:releases` contract. Supply `{:destructor f}` or a contract.")

(explain W035
  "temporal-unproven (a warning of cap-infer): temporal memory safety could not be proven statically at this site (reason and fix are attached; `:enforced-by` records whether the active target provides hardware/software revocation such as CHERIoT or `:none` on plain RISC-V and RVY). Pass `--strict-safety` to turn unproven findings into X003 errors.")

(explain W036
  "spatial-unproven (a warning of cap-infer): spatial bounds safety could not be proven statically at this site (reason and fix are attached; `:enforced-by` records whether the active target provides hardware/software bounds checks such as RVY/CHERIoT/`-softcaps` or `:none` on plain RISC-V). Pass `--strict-safety` to turn unproven findings into X004 errors.")
