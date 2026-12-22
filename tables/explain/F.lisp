;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(explain F001
  "None of the clauses of a `cond-expand` matches the target's features, and there is no `else` clause.")
(explain F002
  "A function that needs a feature is called from code that may run where the feature is absent. Guard the call with `feature-present?`.")
(explain F003
  "The permissions asked for cannot be represented in this target's capability format.")
(explain F004
  "The operation exists only with another capability format, or only with capabilities in hardware.")
(explain F005
  "A CHERIoT compartment entry (`:entry true`) is called only by name: through the switcher from another compartment, or directly from its own, with stack arguments in `ct0`. Its address cannot be taken as a `fn` value, because a call through one jumps through `t0` and would bypass the switcher. Call it by name instead.")
