;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(explain R001
  "A closing parenthesis was found where no list is open. Remove it, or add the missing `(` earlier.")
(explain R002
  "The input ended while a list was still open. Add the missing `)`. More input could fix this, so it is marked incomplete.")
(explain R003
  "The input ended inside a string literal. Add the closing `\"`. More input could fix this, so it is marked incomplete.")
(explain R004
  "The input ended inside a block comment. Block comments nest, so every `#|` needs its own `|#`. More input could fix this, so it is marked incomplete.")
(explain R005
  "A string uses an escape Cap does not accept. The only escapes are `\\a \\b \\t \\n \\r \\\" \\\\` and `\\x` followed by hex digits and `;`, naming a Unicode scalar value.")
(explain R006
  "A run of characters is not an integer, decimal, boolean, character or symbol. Examples: `42u8`, `1+`, `@x`, and numbers R7RS has that Cap leaves out such as `.5`, `+inf.0` and `+i`. Write a typed literal as `(the u8 42)`.")
(explain R007
  "After `#` the reader found something Cap does not read: vectors `#(...)`, datum labels `#0=`, directives `#!...` and anything else that is not `#|`, `#;`, `#\\` or a radix prefix. The old `#t`, `#f`, `#true` and `#false` are written `true` and `false`, and `#u8(...)` is written `(byte-array [...])`.")
(explain R008
  "A `.` stands alone. Cap does not read dotted pairs; write a proper list instead.")
(explain R009
  "A quote abbreviation (`'`, `` ` ``, `,`, `,@`) or a datum comment `#;` is followed by `)` or the end of input instead of a datum.")
(explain R010
  "A token, string literal, nesting depth, node count, macro expansion depth or integer exceeded Cap's limit. Nothing is ever truncated. The limits and their defaults are in specification section 2.3.")
(explain R011
  "The input is not valid UTF-8, contains a NUL byte, starts with a byte-order mark, or has non-ASCII bytes outside a string or comment.")
(explain R012
  "An element of a `(byte-array [...])` is negative or greater than 255.")
(explain R013
  "A list opened with `(` must close with `)`, a vector opened with `[` with `]`, and a map opened with `{` with `}`.")
