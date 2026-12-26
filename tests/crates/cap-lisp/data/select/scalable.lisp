(ns scalable)
;; Task 7.9.1: scalable vectors through slices. The destination slice comes
;; first; every slice must have its length (T01). Without V a scalar loop,
;; with V a strip-mined one; an emulated capability is checked once for the
;; whole span, a hardware one at each element.
(defn vector-add
  [d (slice-mut (vec i32 scalable)), a (slice (vec i32 scalable)), b (slice (vec i32 scalable))]
  (slice-mut (vec i32 scalable) :from d)
  (add.wrap d a b))
(defn vector-not [d (slice-mut (vec i32 scalable)), a (slice (vec i32 scalable))]
  (slice-mut (vec i32 scalable) :from d)
  (not d a))
(defn vector-add64
  [d (slice-mut (vec i64 scalable)), a (slice (vec i64 scalable)), b (slice (vec i64 scalable))]
  (slice-mut (vec i64 scalable) :from d)
  (add.wrap d a b))
