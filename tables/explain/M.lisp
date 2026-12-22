;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(explain M001
  "A macro call does not match any of the macro's rules. Check the number and shape of the arguments against the macro's definition.")
(explain M002
  "A macro's template is malformed: for example an unquote outside a quasiquote, or a splice in a place that does not take a list.")
(explain M003
  "A name introduced by a macro expansion could refer to more than one binding. Hygiene keeps template names and call-site names apart; rename one of them.")
(explain M004
  "A macro tried to produce an `unsafe` form whose `unsafe` word did not come from the caller. Only the caller can open an unsafe region.")
(explain M005
  "A macro template unquotes a name that is not one of the macro's parameters.")
