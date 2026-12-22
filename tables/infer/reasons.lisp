;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(reason unknown-function {:kinds [:temporal :spatial], :fix [:add-contract]}
  "a pointer is passed to a function with no contract")
(reason unknown-allocator {:kinds [:temporal :spatial], :fix [:add-contract]}
  "a pointer comes from a function whose contract says neither who owns it nor how long it is")
(reason integer-cast {:kinds [:temporal :spatial], :fix [:use-uintcap :mark-unsafe]}
  "a pointer was cast to a plain integer, or made from one")
(reason missing-bound {:kinds [:spatial], :fix [:add-attribute :add-check]}
  "the length of an object, or a bound on an index, is not known")
(reason hand-built-container {:kinds [:temporal :spatial], :fix [:add-attribute :mark-unsafe]}
  "a pointer is stored in or loaded from memory: a field, an element or through a pointer")
(reason escaping-alias {:kinds [:temporal], :fix [:remove-free :mark-unsafe]}
  "an object is freed while an alias may live on: kept by a callee or a global")
(reason assembly {:kinds [:temporal :spatial], :fix [:add-contract]}
  "a pointer is an operand of inline assembly")
(reason conditional-leak {:kinds [:raii], :fix [:add-drop :promote-own]}
  "an acquired resource is not released on every exit path")
(reason escaping-owner {:kinds [:raii], :fix [:add-attribute :add-contract]}
  "an acquired resource escapes into an untracked container, global, or uncontracted call")
(reason allocator-mismatch {:kinds [:raii], :fix [:match-release]}
  "a resource is released by a function that does not match its allocator")
(reason longjmp-bypass {:kinds [:raii], :fix [:mark-unsafe]}
  "a non-local longjmp may skip scope-exit RAII destructors")
(reason unknown-destructor {:kinds [:raii], :fix [:add-attribute :add-contract]}
  "an acquired resource or owning record has no known deterministic destructor")

(violation X001 {:kind :temporal, :reasons [:used-after-free :freed-twice :freed-local],
                 :fix [:remove-free]}
  "an object is used or freed after it was freed, on every path or on some")
(violation X002 {:kind :spatial, :reasons [:out-of-bounds :past-end], :fix [:enlarge :add-check]}
  "an access is outside its object on every path")
