;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(explain E001
  "A checked-LISP file must start with exactly one `ns` form.")
(explain E002
  "A form has the wrong number or kind of parts for its keyword. An old spelling is refused here with the new one named: `defun` is `defn`, `module` is `ns`, `defconst` is `(def ^:const ...)` and `defglobal` is `(def ^{...} ...)`.")
(explain E003
  "A name is used where no declaration of it is visible.")
(explain E004
  "A type name does not name a built-in type or a declared one.")
(explain E005
  "An expression has a different type from the one its context requires. Make the conversion explicit. The same code refuses a type used where it cannot be: an atom passed or returned (take `(lease read (atom T))`), a record or array holding an atom or volatile copied, passed or `set!` whole, and a union member holding an owner, a lease, a slice, a `str`, a `(cap T)` or a `(sealed T)`. A union cannot tell which member it holds, so it could neither release an owner nor keep a lease's or capability's guarantee; use a variant. A plain `(ptr T)` member is allowed: it promises nothing, so its uses are unproven already.")
(explain E006
  "A record layout is not valid, for example a capability field that is not aligned to the capability size.")
(explain E007
  "Every `unsafe` region must say why it is correct with `{:safety \"...\"}`.")
(explain E008
  "The input is for a different pass, for example assembly LISP given to `cap-lisp check`.")
(explain E009
  "A function marked `{:inline :always}` must be inlined at every call, as the Linux kernel needs. That fails when the call comes before the function's body (only a `declare` of it is above), or when inlining nests more than 16 deep, which only a recursive function does. Define the function before its first call, or remove `{:inline :always}` from a recursive one.")
