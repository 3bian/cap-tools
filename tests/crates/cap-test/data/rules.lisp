;; Sample rows from draft sections 8.3 and 8.4.
(select-rule and-not-zbb {:priority 5, :requires zbb,
  :match (and ?x (not ?y)), :emit (andn ?d ?x ?y)})
(select-rule and-base {:priority 0,
  :match (and ?x ?y), :emit (and ?d ?x ?y)})
(combine-rule shift-add-zba {:priority 3, :requires zba,
  :match [(slli ?t ?x 1) (add ?d ?t ?y)], :dead ?t,
  :emit (sh1add ?d ?x ?y)})
(vector-row add-i32-v {:priority 10, :requires v,
  :key [add i32 scalable unmasked], :vtype {:sew 32},
  :emit (vadd.vv ?d ?a ?b)})
