;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(select-rule trap
  {:priority 0, :match (trap ?code), :immediate [?code 12],
    :emit [(addi t0 zero ?code) (ebreak)]})
