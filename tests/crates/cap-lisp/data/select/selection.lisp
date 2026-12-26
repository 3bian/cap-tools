(ns selection)
;; Task 7.9: one function per selection scenario; each target's lowering is
;; kept as a golden and checked by hand.

;; andn with Zbb; xori and and without.
(defn and-not [a u64, b u64] u64 (and a (not b)))

;; A vector add: a scalar loop without V; with V, vsetvli from :vtype (sew
;; 32), then vle32.v, vadd.vv and vse32.v, strip-mined.
(defn vector-add [a (vec i32 8), b (vec i32 8)] (vec i32 8) (add.wrap a b))

;; Floating point: F/D instructions only where the target has them.
(defn float-add [x f64, y f64] f64 (add.wrap x y))
