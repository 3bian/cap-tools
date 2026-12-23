;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(select-rule load-capability-rvy
  {:priority 10, :requires (and cheri rvy), :match (load ?a), :type capability,
    :emit (ly ?d ?a)})
(select-rule store-capability-rvy
  {:priority 10, :requires (and cheri rvy), :match (store ?a ?v), :type capability,
    :emit (sy ?v ?a)})
(select-rule load-capability-cheriot
  {:priority 10, :requires (and cheri cheriot), :match (load ?a), :type capability,
    :emit (lc ?d ?a)})
(select-rule store-capability-cheriot
  {:priority 10, :requires (and cheri cheriot), :match (store ?a ?v), :type capability,
    :emit (sc ?v ?a)})
