(ns float)
;; Task 7.10: floats on the hard-float ABIs. F/D rows do the arithmetic,
;; compares and conversions within FLEN; floats and flattened records
;; cross calls in float registers.
(record fd {:repr :c} [a f64, b f64])
(record fi {:repr :c} [a f32, b i32])
(declare take_fi [x i32, s fi] fi)
(defn fadd2 [x f64, y f64] f64 (add.wrap x y))
(defn fless [x f32, y f32] bool (lt x y))
(defn to_int [x f64] i32 (cast.trap i32 x))
(defn to_wide [x f32] i128 (cast i128 x))
(defn from_int [x u32] f64 (cast f64 x))
(defn sum_fd [s fd] f64 (add.wrap (field s a) (field s b)))
(defn call_fi [s fi] fi (take_fi (the i32 3) s))
