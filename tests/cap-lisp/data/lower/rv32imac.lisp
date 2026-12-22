;; --target rv32imac
(ns scenarios)
;; add.trap: 200 + 100 does not fit u8, so T05.
(defn overflow [] u8 (add.trap (the u8 200) (the u8 100)))
;; add.wrap keeps the low 8 bits: 44.
(defn wrapping [] u8 (add.wrap (the u8 200) (the u8 100)))
;; div traps on a zero divisor (T06); div.trap also on MIN / -1 (T05).
(defn quotient [a i32, b i32] i32 (div a b))
(defn checked-quotient [a i32, b i32] i32 (div.trap a b))
;; Arguments are evaluated left to right: f is called before g.
(declare f [] i32)
(declare g [] i32)
(defn order [] i32 (add.trap (f) (g)))
;; The spec's scenario: (f (g) (h)) calls g, then h, then f.
(declare h [] i32)
(declare consume [a i32, b i32] unit)
(defn spec-order [] unit (consume (g) (h)))
;; unreachable is T07.
(defn nowhere [] never (unreachable))
;; A float that does not fit the result is T10.
(defn convert [x f32] i32 (cast.trap i32 x))
;; Locals live in slots; if and while branch on bool.
(defn counted [n u16] u16
  (let [i (the u16 0), total (the u16 0)]
    (while (lt i n)
      (set! total (add.wrap total (if (eq i 3) (the u16 10) (the u16 1))))
      (set! i (add.trap i 1)))
    total))
;; Task 7.5.1: a record read and written, an element (bounds checked,
;; T01), a decimal, a global, and a record passed by reference.
(record pixel {:repr :c} [r u8, g u8, b u8])
(record triple {:repr :c} [a u64, b u64, c u64])
(def frames u32 (the u32 0))
(defn brighten [p pixel] pixel (begin (set! (field p g) (the u8 255)) p))
(defn element [a (array u32 8), i u32] u32 (index a i))
(defn ratio [] f32 0.75)
(defn tick [] u32 (begin (set! frames (add.wrap frames (the u32 1))) frames))
(defn middle [t triple] u64 (field t b))
;; i128 (a pair on RV64, four words and helpers on RV32), a function's
;; address, a tuple and an option passed through.
(defn wide-sum [a i128, b i128] i128 (add.trap a b))
(defn handler [] (fn [] u32) tick)
(defn swap-pair [t (tuple u16 u32)] (tuple u16 u32) t)
(defn maybe [o (option u32)] (option u32) o)
