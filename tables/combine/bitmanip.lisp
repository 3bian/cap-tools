;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(combine-rule shift-add-zba {:priority 3, :requires zba,
    :match [(slli ?t ?x 1) (add ?d ?t ?y)], :dead ?t,
    :emit (sh1add ?d ?x ?y)})
(combine-rule shift2-add-zba {:priority 3, :requires zba,
    :match [(slli ?t ?x 2) (add ?d ?t ?y)], :dead ?t,
    :emit (sh2add ?d ?x ?y)})
(combine-rule shift3-add-zba {:priority 3, :requires zba,
    :match [(slli ?t ?x 3) (add ?d ?t ?y)], :dead ?t,
    :emit (sh3add ?d ?x ?y)})
(combine-rule and-not-zbb {:priority 3, :requires zbb,
    :match [(xori ?t ?y -1) (and ?d ?x ?t)], :dead ?t,
    :emit (andn ?d ?x ?y)})
(combine-rule or-not-zbb {:priority 3, :requires zbb,
    :match [(xori ?t ?y -1) (or ?d ?x ?t)], :dead ?t,
    :emit (orn ?d ?x ?y)})
(combine-rule xor-not-zbb {:priority 3, :requires zbb,
    :match [(xor ?t ?x ?y) (xori ?d ?t -1)], :dead ?t,
    :emit (xnor ?d ?x ?y)})
(combine-rule zero-extend-word-zba {:priority 3, :requires (and zba rv64),
    :match [(slli ?t ?x 32) (srli ?d ?t 32)], :dead ?t,
    :emit (zext.w ?d ?x)})
