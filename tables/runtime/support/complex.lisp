;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(ns runtime.complex)

(record Complex32 {:repr :c} [re f32, im f32])
(record Complex64 {:repr :c} [re f64, im f64])

(defn __cap_cmul_f32 {:abi :c}
  [out (ptr Complex32), a (ptr Complex32), b (ptr Complex32)] unit
  (let [ar (the f32 (field (deref a) re)),
        ai (the f32 (field (deref a) im)),
        br (the f32 (field (deref b) re)),
        bi (the f32 (field (deref b) im))]
    (set! (field (deref out) re)
          (sub.wrap (mul.wrap ar br) (mul.wrap ai bi)))
    (set! (field (deref out) im)
          (add.wrap (mul.wrap ar bi) (mul.wrap ai br)))))

(defn __cap_cmul_f64 {:abi :c}
  [out (ptr Complex64), a (ptr Complex64), b (ptr Complex64)] unit
  (let [ar (the f64 (field (deref a) re)),
        ai (the f64 (field (deref a) im)),
        br (the f64 (field (deref b) re)),
        bi (the f64 (field (deref b) im))]
    (set! (field (deref out) re)
          (sub.wrap (mul.wrap ar br) (mul.wrap ai bi)))
    (set! (field (deref out) im)
          (add.wrap (mul.wrap ar bi) (mul.wrap ai br)))))

(defn __cap_cdiv_f32 {:abi :c}
  [out (ptr Complex32), a (ptr Complex32), b (ptr Complex32)] unit
  (let [ar (the f32 (field (deref a) re)),
        ai (the f32 (field (deref a) im)),
        br (the f32 (field (deref b) re)),
        bi (the f32 (field (deref b) im)),
        abr (the f32 (if (lt br (the f32 0.0)) (sub.wrap (the f32 0.0) br) br)),
        abi (the f32 (if (lt bi (the f32 0.0)) (sub.wrap (the f32 0.0) bi) bi))]
    (if (le abi abr)
      (let [r (the f32 (div bi br)),
            denom (the f32 (add.wrap br (mul.wrap bi r)))]
        (set! (field (deref out) re) (div (add.wrap ar (mul.wrap ai r)) denom))
        (set! (field (deref out) im) (div (sub.wrap ai (mul.wrap ar r)) denom)))
      (let [r (the f32 (div br bi)),
            denom (the f32 (add.wrap bi (mul.wrap br r)))]
        (set! (field (deref out) re) (div (add.wrap (mul.wrap ar r) ai) denom))
        (set! (field (deref out) im) (div (sub.wrap (mul.wrap ai r) ar) denom))))))

(defn __cap_cdiv_f64 {:abi :c}
  [out (ptr Complex64), a (ptr Complex64), b (ptr Complex64)] unit
  (let [ar (the f64 (field (deref a) re)),
        ai (the f64 (field (deref a) im)),
        br (the f64 (field (deref b) re)),
        bi (the f64 (field (deref b) im)),
        abr (the f64 (if (lt br (the f64 0.0)) (sub.wrap (the f64 0.0) br) br)),
        abi (the f64 (if (lt bi (the f64 0.0)) (sub.wrap (the f64 0.0) bi) bi))]
    (if (le abi abr)
      (let [r (the f64 (div bi br)),
            denom (the f64 (add.wrap br (mul.wrap bi r)))]
        (set! (field (deref out) re) (div (add.wrap ar (mul.wrap ai r)) denom))
        (set! (field (deref out) im) (div (sub.wrap ai (mul.wrap ar r)) denom)))
      (let [r (the f64 (div br bi)),
            denom (the f64 (add.wrap bi (mul.wrap br r)))]
        (set! (field (deref out) re) (div (add.wrap (mul.wrap ar r) ai) denom))
        (set! (field (deref out) im) (div (sub.wrap (mul.wrap ai r) ar) denom))))))

(defn sqrt_f32 {:private true} [x f32] f32
  (if (le x (the f32 0.0))
    (the f32 0.0)
    (let [^:mut g (the f32 x), ^:mut i (the u32 0)]
      (while (lt i 12)
        (set! g (mul.wrap (the f32 0.5) (add.wrap g (div x g))))
        (set! i (add.wrap i 1)))
      g)))

(defn sqrt_f64 {:private true} [x f64] f64
  (if (le x (the f64 0.0))
    (the f64 0.0)
    (let [^:mut g (the f64 x), ^:mut i (the u32 0)]
      (while (lt i 20)
        (set! g (mul.wrap (the f64 0.5) (add.wrap g (div x g))))
        (set! i (add.wrap i 1)))
      g)))

(defn __cap_cabs_f32 {:abi :c} [re f32, im f32] f32
  (let [a (the f32 (if (lt re (the f32 0.0)) (sub.wrap (the f32 0.0) re) re)),
        b (the f32 (if (lt im (the f32 0.0)) (sub.wrap (the f32 0.0) im) im)),
        hi (the f32 (if (gt a b) a b)),
        lo (the f32 (if (gt a b) b a))]
    (if (eq hi (the f32 0.0))
      (the f32 0.0)
      (let [q (the f32 (div lo hi))]
        (mul.wrap hi (sqrt_f32 (add.wrap (the f32 1.0) (mul.wrap q q))))))))

(defn __cap_cabs_f64 {:abi :c} [re f64, im f64] f64
  (let [a (the f64 (if (lt re (the f64 0.0)) (sub.wrap (the f64 0.0) re) re)),
        b (the f64 (if (lt im (the f64 0.0)) (sub.wrap (the f64 0.0) im) im)),
        hi (the f64 (if (gt a b) a b)),
        lo (the f64 (if (gt a b) b a))]
    (if (eq hi (the f64 0.0))
      (the f64 0.0)
      (let [q (the f64 (div lo hi))]
        (mul.wrap hi (sqrt_f64 (add.wrap (the f64 1.0) (mul.wrap q q))))))))
