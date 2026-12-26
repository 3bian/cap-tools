(ns m)
;; A write while a read lease is live (L003), for the lease facts golden.
(declare look [r (lease read u32)] unit)
(defn conflict [x u32] unit
  (let [r (borrow x)]
    (set! x 2)
    (look r)))
