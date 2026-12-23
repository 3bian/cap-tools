;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(ns runtime.int128_rv32)

(record Dw {:private true, :repr :c} [low u32, high u32])

(defn ones {:private true} [] u32
  (sub.wrap (the u32 0) 1))

(defn bit_not {:private true} [v u32] u32
  (xor v (ones)))

(defn trap_5 {:private true} [] never
  (unsafe {:safety "raises T05 as a trap block does: the code in t0, then ebreak"}
    (asm [] (addi t0 zero 5) (ebreak)))
  (unreachable))

(defn pair_of {:private true} [low u32, high u32] Dw
  (make Dw {:low low, :high high}))

(defn negative {:private true} [x Dw] bool
  (lt (cast i32 (field x high)) 0))

(defn p_shl {:private true} [x Dw, n u32] Dw
  (if (ne (and n 32) 0)
    (pair_of 0 (shl.mask (field x low) (and n 31)))
    (if (eq (and n 31) 0)
      x
      (pair_of (shl.mask (field x low) n)
        (or (shl.mask (field x high) n) (shr.mask (field x low) (sub.wrap (the u32 32) n)))))))

(defn p_shr {:private true} [x Dw, n u32] Dw
  (if (ne (and n 32) 0)
    (pair_of (shr.mask (field x high) (and n 31)) 0)
    (if (eq (and n 31) 0)
      x
      (pair_of
        (or (shr.mask (field x low) n) (shl.mask (field x high) (sub.wrap (the u32 32) n)))
        (shr.mask (field x high) n)))))

(defn p_sar {:private true} [x Dw, n u32] Dw
  (let [h (the i32 (cast i32 (field x high)))]
    (if (ne (and n 32) 0)
      (pair_of (cast u32 (sar.mask h (and n 31))) (cast u32 (sar.mask h 31)))
      (if (eq (and n 31) 0)
        x
        (pair_of
          (or (shr.mask (field x low) n) (shl.mask (field x high) (sub.wrap (the u32 32) n)))
          (cast u32 (sar.mask h n)))))))

(defn p_eq {:private true} [a Dw, b Dw] bool
  (if (eq (field a low) (field b low)) (eq (field a high) (field b high)) false))

(defn p_lt {:private true} [a Dw, b Dw] bool
  (if (ne (field a high) (field b high))
    (lt (field a high) (field b high))
    (lt (field a low) (field b low))))

(defn p_add {:private true} [a Dw, b Dw] Dw
  (let [low (the u32 (add.wrap (field a low) (field b low)))]
    (pair_of low
      (add.wrap (add.wrap (field a high) (field b high)) (if (lt low (field a low)) 1 0)))))

(defn p_sub {:private true} [a Dw, b Dw] Dw
  (pair_of (sub.wrap (field a low) (field b low))
    (sub.wrap (sub.wrap (field a high) (field b high))
      (if (lt (field a low) (field b low)) 1 0))))

(defn p_negate {:private true} [a Dw] Dw
  (p_sub (pair_of 0 0) a))

(defn p_magnitude {:private true} [a Dw] Dw
  (if (negative a) (p_negate a) a))

(defn mul_wide {:private true} [a u32, b u32] Dw
  (let [m (the u32 0xffff),
      al (the u32 (and a m)), ah (the u32 (shr.mask a 16)),
      bl (the u32 (and b m)), bh (the u32 (shr.mask b 16)),
      ll (the u32 (mul.wrap al bl)), lh (the u32 (mul.wrap al bh)),
      hl (the u32 (mul.wrap ah bl)), hh (the u32 (mul.wrap ah bh)),
      mid (the u32 (add.wrap (add.wrap (shr.mask ll 16) (and lh m)) (and hl m)))]
    (pair_of (or (and ll m) (shl.mask mid 16))
      (add.wrap (add.wrap (add.wrap hh (shr.mask lh 16)) (shr.mask hl 16)) (shr.mask mid 16)))))

(record Product {:private true} [value Dw, fits bool])

(defn product {:private true} [a Dw, b Dw] Product
  (let [low (the Dw (mul_wide (field a low) (field b low))),
      cross1 (the Dw (mul_wide (field a high) (field b low))),
      cross2 (the Dw (mul_wide (field a low) (field b high))),
      sum (the u32 (add.wrap (field low high) (field cross1 low))),
      sum2 (the u32 (add.wrap sum (field cross2 low))),
      fits (the bool (if (if (ne (field a high) 0) (ne (field b high) 0) false)
          false
          (if (ne (field cross1 high) 0) false
            (if (ne (field cross2 high) 0) false
              (if (lt sum (field low high)) false (ge sum2 sum))))))]
    (make Product {:value (pair_of (field low low) sum2), :fits fits})))

(defn signed_product {:private true} [a Dw, b Dw] Product
  (let [minus (the bool (ne (negative a) (negative b))),
      p (the Product (product (p_magnitude a) (p_magnitude b))),
      m (the Dw (field p value)),
      top (the Dw (pair_of 0 (shl.mask (the u32 1) 31))),
      fits (the bool (if (field p fits)
          (if minus (not (p_lt top m)) (p_lt m top))
          false))]
    (make Product {:value (if minus (p_negate m) m), :fits fits})))

(record DivMod {:private true} [quotient Dw, remainder Dw])

(defn udivmod {:private true} [a Dw, b Dw] DivMod
  (if (if (eq (field a high) 0) (eq (field b high) 0) false)
    (make DivMod {:quotient (pair_of (div (field a low) (field b low)) 0),
        :remainder (pair_of (rem (field a low) (field b low)) 0)})
    (let
      [^:mut x (the Dw a), ^:mut q (the Dw (pair_of 0 0)), ^:mut r (the Dw (pair_of 0 0)),
        ^:mut i (the u32 0)]
      (while (lt i 64)
        (set! r (p_shl r 1))
        (set! r (pair_of (or (field r low) (shr.mask (field x high) 31)) (field r high)))
        (set! x (p_shl x 1))
        (set! q (p_shl q 1))
        (if (not (p_lt r b))
          (begin
            (set! r (p_sub r b))
            (set! q (pair_of (or (field q low) 1) (field q high)))))
        (set! i (add.wrap i 1)))
      (make DivMod {:quotient q, :remainder r}))))

(defn sdiv {:private true} [a Dw, b Dw] Dw
  (let [q (the Dw (field (udivmod (p_magnitude a) (p_magnitude b)) quotient))]
    (if (ne (negative a) (negative b)) (p_negate q) q)))

(defn smod {:private true} [a Dw, b Dw] Dw
  (let [r (the Dw (field (udivmod (p_magnitude a) (p_magnitude b)) remainder))]
    (if (negative a) (p_negate r) r)))

(deftype Q (array u32 4))

(record QC {:private true} [v Q, carry bool])

(record QM {:private true} [v Q, wide bool, top bool])

(record QR {:private true} [q Q, r Q])

(defn q_zero_value {:private true} [] Q
  (make (array u32 4) 0 0 0 0))

(defn q_word {:private true} [a Q, i usize] u32
  (index a i))

(defn qzero {:private true} [a Q] bool
  (eq (or (or (index a 0) (index a 1)) (or (index a 2) (index a 3))) 0))

(defn qneg {:private true} [a Q] bool
  (ne (shr.mask (index a 3) 31) 0))

(defn qadd {:private true} [a Q, b Q] QC
  (let [^:mut d (the Q (q_zero_value)), ^:mut c (the Dw (pair_of 0 0)), ^:mut i (the usize 0)]
    (while (lt i 4)
      (set! c (p_add (p_add c (pair_of (index a i) 0)) (pair_of (index b i) 0)))
      (set! (index d i) (field c low))
      (set! c (pair_of (field c high) 0))
      (set! i (add.wrap i 1)))
    (make QC {:v d, :carry (ne (field c low) 0)})))

(defn qsub {:private true} [a Q, b Q] QC
  (let [^:mut d (the Q (q_zero_value)), ^:mut borrow (the bool false), ^:mut i (the usize 0)]
    (while (lt i 4)
      (let [x (the u32 (index a i)), y (the u32 (index b i))]
        (set! (index d i) (sub.wrap (sub.wrap x y) (if borrow 1 0)))
        (set! borrow (if (lt x y) true (if (eq x y) borrow false))))
      (set! i (add.wrap i 1)))
    (make QC {:v d, :carry borrow})))

(defn qnegate {:private true} [a Q] Q
  (field (qsub (q_zero_value) a) v))

(defn qcmpu {:private true} [a Q, b Q] i32
  (let [^:mut i (the usize 4), ^:mut r (the i32 0)]
    (while (if (eq r 0) (gt i 0) false)
      (set! i (sub.wrap i 1))
      (if (ne (index a i) (index b i))
        (set! r (if (gt (index a i) (index b i)) 1 -1))))
    r))

(defn qcmps {:private true} [a Q, b Q] i32
  (if (ne (qneg a) (qneg b))
    (if (qneg a) -1 1)
    (qcmpu a b)))

(defn qmax {:private true} [s bool] Q
  (make (array u32 4) (ones) (ones) (ones) (if s 0x7fffffff (ones))))

(defn qmin {:private true} [s bool] Q
  (make (array u32 4) 0 0 0 (if s 0x80000000 0)))

(defn qmulu {:private true} [a Q, b Q] QM
  (let [^:mut p (the (array u32 8) (make (array u32 8) 0 0 0 0 0 0 0 0)), ^:mut i (the usize 0)]
    (while (lt i 4)
      (let [^:mut c (the Dw (pair_of 0 0)), ^:mut j (the usize 0)]
        (while (lt j 4)
          (set! c
            (p_add (p_add c (mul_wide (index a i) (index b j)))
              (pair_of (index p (add.wrap i j)) 0)))
          (set! (index p (add.wrap i j)) (field c low))
          (set! c (pair_of (field c high) 0))
          (set! j (add.wrap j 1)))
        (set! (index p (add.wrap i 4)) (field c low)))
      (set! i (add.wrap i 1)))
    (make QM {:v (make (array u32 4) (index p 0) (index p 1) (index p 2) (index p 3)),
        :wide (ne (or (or (index p 4) (index p 5)) (or (index p 6) (index p 7))) 0),
        :top (ne (shr.mask (index p 3) 31) 0)})))

(defn qmuls {:private true} [a Q, b Q] QC
  (let [na (the bool (qneg a)), nb (the bool (qneg b)),
      m (the QM (qmulu (if na (qnegate a) a) (if nb (qnegate b) b))),
      minus (the bool (ne na nb)),
      limit (the Q (make (array u32 4) 0 0 0 0x80000000)),
      over
      (the bool
        (if (field m wide) true (if minus (gt (qcmpu (field m v) limit) 0) (field m top))))]
    (make QC {:v (if minus (qnegate (field m v)) (field m v)), :carry over})))

(defn qshl {:private true} [a Q, s u32] Q
  (let [^:mut t (the Q (q_zero_value)), ^:mut i (the i32 3)]
    (while (ge i 0)
      (let [src (the i32 (sub.wrap i (cast i32 (div s 32)))),
          bits (the u32 (rem s 32)),
          ^:mut v (the u32 (if (ge src 0) (shl.mask (index a (cast usize src)) bits) 0))]
        (if (if (ne bits 0) (ge (sub.wrap src 1) 0) false)
          (set! v
            (or v
              (shr.mask (index a (cast usize (sub.wrap src 1))) (sub.wrap (the u32 32) bits)))))
        (set! (index t (cast usize i)) v))
      (set! i (sub.wrap i 1)))
    t))

(defn qshr {:private true} [a Q, s u32, arith bool] Q
  (let [fill (the u32 (if (if arith (qneg a) false) (ones) 0)),
      ^:mut t (the Q (q_zero_value)),
      ^:mut i (the u32 0)]
    (while (lt i 4)
      (let [src (the u32 (add.wrap i (div s 32))),
          bits (the u32 (rem s 32)),
          lo (the u32 (if (lt src 4) (index a (cast usize src)) fill)),
          hi
          (the u32 (if (lt (add.wrap src 1) 4) (index a (cast usize (add.wrap src 1))) fill))]
        (set! (index t (cast usize i))
          (if (ne bits 0) (or (shr.mask lo bits) (shl.mask hi (sub.wrap (the u32 32) bits)))
            lo)))
      (set! i (add.wrap i 1)))
    t))

(defn qdivu {:private true} [a Q, b Q] QR
  (let [^:mut r (the Q (q_zero_value)), ^:mut q (the Q (q_zero_value)), ^:mut bit (the i32 127)]
    (while (ge bit 0)
      (let [word (the usize (cast usize (div bit 32))), shift (the u32 (cast u32 (rem bit 32)))]
        (set! r (qshl r 1))
        (set! (index r 0) (or (index r 0) (and (shr.mask (index a word) shift) 1)))
        (if (ge (qcmpu r b) 0)
          (begin
            (set! r (field (qsub r b) v))
            (set! (index q word) (or (index q word) (shl.mask (the u32 1) shift))))))
      (set! bit (sub.wrap bit 1)))
    (make QR {:q q, :r r})))

(defn qdivs {:private true} [a Q, b Q] QR
  (let [na (the bool (qneg a)), nb (the bool (qneg b)),
      u (the QR (qdivu (if na (qnegate a) a) (if nb (qnegate b) b)))]
    (make QR {:q (if (ne na nb) (qnegate (field u q)) (field u q)),
        :r (if na (qnegate (field u r)) (field u r))})))

(defn sadd_over {:private true} [a Q, b Q, r Q] bool
  (if (eq (qneg a) (qneg b)) (ne (qneg r) (qneg a)) false))

(defn ssub_over {:private true} [a Q, b Q, r Q] bool
  (if (ne (qneg a) (qneg b)) (ne (qneg r) (qneg a)) false))

(defn qminus_one {:private true} [b Q] bool
  (eq (and (and (index b 0) (index b 1)) (and (index b 2) (index b 3))) (ones)))

(defn qis_min {:private true} [a Q] bool
  (if (eq (index a 0) 0)
    (if (eq (index a 1) 0) (if (eq (index a 2) 0) (eq (index a 3) 0x80000000) false) false)
    false))

(defn load {:private true} [p (ptr Q)] Q
  (unsafe {:safety "the caller passes a valid four-word slot for each operand"}
    (deref p)))

(defn store {:private true} [p (ptr Q), v Q] unit
  (unsafe {:safety "the caller passes a valid four-word slot for the result"}
    (set! (deref p) v)))

(defn __cap_add_wrap_i128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] unit
  (let [x (the Q (load a)), y (the Q (load b))]
    (store d (field (qadd x y) v))))

(defn __cap_add_wrap_u128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] unit
  (let [x (the Q (load a)), y (the Q (load b))]
    (store d (field (qadd x y) v))))

(defn __cap_sub_wrap_i128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] unit
  (let [x (the Q (load a)), y (the Q (load b))]
    (store d (field (qsub x y) v))))

(defn __cap_sub_wrap_u128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] unit
  (let [x (the Q (load a)), y (the Q (load b))]
    (store d (field (qsub x y) v))))

(defn __cap_mul_wrap_i128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] unit
  (let [x (the Q (load a)), y (the Q (load b))]
    (store d (field (qmulu x y) v))))

(defn __cap_mul_wrap_u128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] unit
  (let [x (the Q (load a)), y (the Q (load b))]
    (store d (field (qmulu x y) v))))

(defn __cap_add_trap_i128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] i32
  (let [x (the Q (load a)),
      y (the Q (load b)),
      r (the Q (field (qadd x y) v))]
    (if (sadd_over x y r) 5 (begin (store d r) 0))))

(defn __cap_add_trap_u128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] i32
  (let [x (the Q (load a)),
      y (the Q (load b)),
      r (the QC (qadd x y))]
    (if (field r carry) 5 (begin (store d (field r v)) 0))))

(defn __cap_sub_trap_i128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] i32
  (let [x (the Q (load a)),
      y (the Q (load b)),
      r (the Q (field (qsub x y) v))]
    (if (ssub_over x y r) 5 (begin (store d r) 0))))

(defn __cap_sub_trap_u128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] i32
  (let [x (the Q (load a)),
      y (the Q (load b)),
      r (the QC (qsub x y))]
    (if (field r carry) 5 (begin (store d (field r v)) 0))))

(defn __cap_mul_trap_i128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] i32
  (let [x (the Q (load a)),
      y (the Q (load b)),
      r (the QC (qmuls x y))]
    (if (field r carry) 5 (begin (store d (field r v)) 0))))

(defn __cap_mul_trap_u128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] i32
  (let [x (the Q (load a)),
      y (the Q (load b)),
      r (the QM (qmulu x y))]
    (if (field r wide) 5 (begin (store d (field r v)) 0))))

(defn __cap_add_sat_i128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] unit
  (let [x (the Q (load a)),
      y (the Q (load b)),
      r (the Q (field (qadd x y) v))]
    (store d (if (sadd_over x y r) (if (qneg x) (qmin true) (qmax true)) r))))

(defn __cap_add_sat_u128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] unit
  (let [x (the Q (load a)),
      y (the Q (load b)),
      r (the QC (qadd x y))]
    (store d (if (field r carry) (qmax false) (field r v)))))

(defn __cap_sub_sat_i128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] unit
  (let [x (the Q (load a)),
      y (the Q (load b)),
      r (the Q (field (qsub x y) v))]
    (store d (if (ssub_over x y r) (if (qneg x) (qmin true) (qmax true)) r))))

(defn __cap_sub_sat_u128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] unit
  (let [x (the Q (load a)),
      y (the Q (load b)),
      r (the QC (qsub x y))]
    (store d (if (field r carry) (qmin false) (field r v)))))

(defn __cap_mul_sat_i128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] unit
  (let [x (the Q (load a)),
      y (the Q (load b)),
      r (the QC (qmuls x y))]
    (store d
      (if (field r carry) (if (ne (qneg x) (qneg y)) (qmin true) (qmax true)) (field r v)))))

(defn __cap_mul_sat_u128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] unit
  (let [x (the Q (load a)),
      y (the Q (load b)),
      r (the QM (qmulu x y))]
    (store d (if (field r wide) (qmax false) (field r v)))))

(defn __cap_div_i128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] i32
  (let [x (the Q (load a)), y (the Q (load b))]
    (if (qzero y) 6 (begin (store d (field (qdivs x y) q)) 0))))

(defn __cap_div_u128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] i32
  (let [x (the Q (load a)), y (the Q (load b))]
    (if (qzero y) 6 (begin (store d (field (qdivu x y) q)) 0))))

(defn __cap_div_trap_i128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] i32
  (let [x (the Q (load a)), y (the Q (load b))]
    (if (qzero y) 6
      (if (if (qis_min x) (qminus_one y) false) 5 (begin (store d (field (qdivs x y) q)) 0)))))

(defn __cap_div_trap_u128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] i32
  (let [x (the Q (load a)), y (the Q (load b))]
    (if (qzero y) 6 (begin (store d (field (qdivu x y) q)) 0))))

(defn __cap_rem_i128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] i32
  (let [x (the Q (load a)), y (the Q (load b))]
    (if (qzero y) 6 (begin (store d (field (qdivs x y) r)) 0))))

(defn __cap_rem_u128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] i32
  (let [x (the Q (load a)), y (the Q (load b))]
    (if (qzero y) 6 (begin (store d (field (qdivu x y) r)) 0))))

(defn __cap_rem_trap_i128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] i32
  (let [x (the Q (load a)), y (the Q (load b))]
    (if (qzero y) 6 (begin (store d (field (qdivs x y) r)) 0))))

(defn __cap_rem_trap_u128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] i32
  (let [x (the Q (load a)), y (the Q (load b))]
    (if (qzero y) 6 (begin (store d (field (qdivu x y) r)) 0))))

(defn __cap_and_i128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] unit
  (let [x (the Q (load a)), y (the Q (load b))]
    (store d
      (make (array u32 4) (and (index x 0) (index y 0)) (and (index x 1) (index y 1))
        (and (index x 2) (index y 2)) (and (index x 3) (index y 3))))))

(defn __cap_and_u128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] unit
  (let [x (the Q (load a)), y (the Q (load b))]
    (store d
      (make (array u32 4) (and (index x 0) (index y 0)) (and (index x 1) (index y 1))
        (and (index x 2) (index y 2)) (and (index x 3) (index y 3))))))

(defn __cap_or_i128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] unit
  (let [x (the Q (load a)), y (the Q (load b))]
    (store d
      (make (array u32 4) (or (index x 0) (index y 0)) (or (index x 1) (index y 1))
        (or (index x 2) (index y 2)) (or (index x 3) (index y 3))))))

(defn __cap_or_u128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] unit
  (let [x (the Q (load a)), y (the Q (load b))]
    (store d
      (make (array u32 4) (or (index x 0) (index y 0)) (or (index x 1) (index y 1))
        (or (index x 2) (index y 2)) (or (index x 3) (index y 3))))))

(defn __cap_xor_i128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] unit
  (let [x (the Q (load a)), y (the Q (load b))]
    (store d
      (make (array u32 4) (xor (index x 0) (index y 0)) (xor (index x 1) (index y 1))
        (xor (index x 2) (index y 2)) (xor (index x 3) (index y 3))))))

(defn __cap_xor_u128 {:abi :c} [d (ptr Q), a (ptr Q), b (ptr Q)] unit
  (let [x (the Q (load a)), y (the Q (load b))]
    (store d
      (make (array u32 4) (xor (index x 0) (index y 0)) (xor (index x 1) (index y 1))
        (xor (index x 2) (index y 2)) (xor (index x 3) (index y 3))))))

(defn __cap_not_i128 {:abi :c} [d (ptr Q), a (ptr Q)] unit
  (let [x (the Q (load a))]
    (store d
      (make (array u32 4) (bit_not (index x 0)) (bit_not (index x 1)) (bit_not (index x 2))
        (bit_not (index x 3))))))

(defn __cap_not_u128 {:abi :c} [d (ptr Q), a (ptr Q)] unit
  (let [x (the Q (load a))]
    (store d
      (make (array u32 4) (bit_not (index x 0)) (bit_not (index x 1)) (bit_not (index x 2))
        (bit_not (index x 3))))))

(defn __cap_shl_mask_i128 {:abi :c} [d (ptr Q), a (ptr Q), n i32] unit
  (let [x (the Q (load a))]
    (store d (qshl x (and (cast u32 n) 127)))))

(defn __cap_shl_mask_u128 {:abi :c} [d (ptr Q), a (ptr Q), n i32] unit
  (let [x (the Q (load a))]
    (store d (qshl x (and (cast u32 n) 127)))))

(defn __cap_shr_mask_i128 {:abi :c} [d (ptr Q), a (ptr Q), n i32] unit
  (let [x (the Q (load a))]
    (store d (qshr x (and (cast u32 n) 127) false))))

(defn __cap_shr_mask_u128 {:abi :c} [d (ptr Q), a (ptr Q), n i32] unit
  (let [x (the Q (load a))]
    (store d (qshr x (and (cast u32 n) 127) false))))

(defn __cap_sar_mask_i128 {:abi :c} [d (ptr Q), a (ptr Q), n i32] unit
  (let [x (the Q (load a))]
    (store d (qshr x (and (cast u32 n) 127) true))))

(defn __cap_sar_mask_u128 {:abi :c} [d (ptr Q), a (ptr Q), n i32] unit
  (let [x (the Q (load a))]
    (store d (qshr x (and (cast u32 n) 127) true))))

(defn __cap_shl_trap_i128 {:abi :c} [d (ptr Q), a (ptr Q), n i32] i32
  (let [x (the Q (load a))]
    (if (if (lt n 0) true (ge n 128))
      5
      (let [r (the Q (qshl x (cast u32 n)))]
        (if (ne (qcmpu (qshr r (cast u32 n) true) x) 0) 5 (begin (store d r) 0))))))

(defn __cap_shl_trap_u128 {:abi :c} [d (ptr Q), a (ptr Q), n i32] i32
  (let [x (the Q (load a))]
    (if (if (lt n 0) true (ge n 128))
      5
      (let [r (the Q (qshl x (cast u32 n)))]
        (if (ne (qcmpu (qshr r (cast u32 n) false) x) 0) 5 (begin (store d r) 0))))))

(defn __cap_shr_trap_i128 {:abi :c} [d (ptr Q), a (ptr Q), n i32] i32
  (let [x (the Q (load a))]
    (if (if (lt n 0) true (ge n 128)) 5 (begin (store d (qshr x (cast u32 n) false)) 0))))

(defn __cap_shr_trap_u128 {:abi :c} [d (ptr Q), a (ptr Q), n i32] i32
  (let [x (the Q (load a))]
    (if (if (lt n 0) true (ge n 128)) 5 (begin (store d (qshr x (cast u32 n) false)) 0))))

(defn __cap_sar_trap_i128 {:abi :c} [d (ptr Q), a (ptr Q), n i32] i32
  (let [x (the Q (load a))]
    (if (if (lt n 0) true (ge n 128)) 5 (begin (store d (qshr x (cast u32 n) true)) 0))))

(defn __cap_sar_trap_u128 {:abi :c} [d (ptr Q), a (ptr Q), n i32] i32
  (let [x (the Q (load a))]
    (if (if (lt n 0) true (ge n 128)) 5 (begin (store d (qshr x (cast u32 n) true)) 0))))

(defn __cap_cmp_i128 {:abi :c} [a (ptr Q), b (ptr Q)] i32
  (qcmps (load a) (load b)))

(defn __cap_cmp_u128 {:abi :c} [a (ptr Q), b (ptr Q)] i32
  (qcmpu (load a) (load b)))

(defn f2i {:private true}
  [d (ptr Q), minus bool, exponent i32, mantissa Dw, fraction_bits i32, special bool, nan bool,
    signed_result bool, saturate bool] i32
  (if nan
    (if saturate (begin (store d (qmin false)) 0) 5)
    (let [^:mut m (the Q (q_zero_value)), ^:mut over (the bool special)]
      (if (not special)
        (let [shift (the i32 (sub.wrap exponent fraction_bits))]
          (set! (index m 0) (field mantissa low))
          (set! (index m 1) (field mantissa high))
          (if (lt shift 0)
            (if (ge (sub.wrap 0 shift) 64)
              (set! m (q_zero_value))
              (let [x (the Dw (p_shr mantissa (cast u32 (sub.wrap 0 shift))))]
                (set! (index m 0) (field x low))
                (set! (index m 1) (field x high))))
            (if (gt shift 0)
              (if (ge exponent 128) (set! over true) (set! m (qshl m (cast u32 shift))))))))
      (if (not over)
        (if signed_result
          (let [c (the i32 (qcmpu m (make (array u32 4) 0 0 0 0x80000000)))]
            (if (if minus (gt c 0) (ge c 0)) (set! over true)))
          (if (if minus (not (qzero m)) false) (set! over true))))
      (if over
        (if (not saturate)
          5
          (begin (store d (if minus (qmin signed_result) (qmax signed_result))) 0))
        (begin (store d (if minus (qnegate m) m)) 0)))))

(defn f2i_sf {:private true} [d (ptr Q), x u32, signed_result bool, saturate bool] i32
  (let [e (the u32 (and (shr.mask x 23) 255)), f (the u32 (and x 0x7fffff))]
    (f2i d (ne (shr.mask x 31) 0) (sub.wrap (cast i32 e) 127)
      (pair_of (if (ne e 0) (or f 0x800000) f) 0) 23
      (eq e 255) (if (eq e 255) (ne f 0) false) signed_result saturate)))

(defn f2i_df {:private true} [d (ptr Q), x Dw, signed_result bool, saturate bool] i32
  (let [e (the u32 (and (shr.mask (field x high) 20) 2047)),
      f (the Dw (pair_of (field x low) (and (field x high) 0xfffff)))]
    (f2i d (ne (shr.mask (field x high) 31) 0) (sub.wrap (cast i32 e) 1023)
      (if (ne e 0) (pair_of (field f low) (or (field f high) 0x100000)) f) 52
      (eq e 2047) (if (eq e 2047) (if (ne (field f low) 0) true (ne (field f high) 0)) false)
      signed_result saturate)))

(defn __cap_f2i_trap_sf_i128 {:abi :c} [d (ptr Q), x u32] i32 (f2i_sf d x true false))

(defn __cap_f2i_trap_sf_u128 {:abi :c} [d (ptr Q), x u32] i32 (f2i_sf d x false false))

(defn __cap_f2i_trap_df_i128 {:abi :c} [d (ptr Q), x Dw] i32 (f2i_df d x true false))

(defn __cap_f2i_trap_df_u128 {:abi :c} [d (ptr Q), x Dw] i32 (f2i_df d x false false))

(defn __cap_f2i_sat_sf_i128 {:abi :c} [d (ptr Q), x u32] i32 (f2i_sf d x true true))

(defn __cap_f2i_sat_sf_u128 {:abi :c} [d (ptr Q), x u32] i32 (f2i_sf d x false true))

(defn __cap_f2i_sat_df_i128 {:abi :c} [d (ptr Q), x Dw] i32 (f2i_df d x true true))

(defn __cap_f2i_sat_df_u128 {:abi :c} [d (ptr Q), x Dw] i32 (f2i_df d x false true))

(defn i2f {:private true} [a Q, signed_source bool, precision i32, bias i32, width i32] Dw
  (let [minus (the bool (if signed_source (qneg a) false)),
      m (the Q (if minus (qnegate a) a)),
      sign
      (the Dw (if minus (p_shl (pair_of 1 0) (cast u32 (sub.wrap width 1))) (pair_of 0 0))),
      all_exponent (the i32 (if (eq width 32) 255 2047))]
    (if (qzero m)
      sign
      (let [^:mut top (the i32 127)]
        (while
          (eq (and (shr.mask (index m (cast usize (div top 32))) (cast u32 (rem top 32))) 1) 0)
          (set! top (sub.wrap top 1)))
        (let [^:mut q (the Dw (pair_of 0 0)), ^:mut e (the i32 top)]
          (if (lt top precision)
            (let [t (the Q (qshl m (cast u32 (sub.wrap (sub.wrap precision 1) top))))]
              (set! q (pair_of (index t 0) (index t 1))))
            (let [drop (the i32 (sub.wrap top (sub.wrap precision 1))),
                t (the Q (qshr m (cast u32 drop) false)),
                back (the Q (qshl t (cast u32 drop))),
                low (the Q (field (qsub m back) v)),
                ^:mut half (the Q (q_zero_value))]
              (set! (index half (cast usize (div (sub.wrap drop 1) 32)))
                (shl.mask (the u32 1) (cast u32 (rem (sub.wrap drop 1) 32))))
              (set! q (pair_of (index t 0) (index t 1)))
              (let [c (the i32 (qcmpu low half))]
                (if (if (gt c 0) true (if (eq c 0) (ne (and (field q low) 1) 0) false))
                  (begin
                    (set! q (p_add q (pair_of 1 0)))
                    (if (p_eq q (p_shl (pair_of 1 0) (cast u32 precision)))
                      (begin
                        (set! q (p_shr q 1))
                        (set! e (add.wrap e 1)))))))))
          (let
            [fraction
              (the Dw
                (p_sub (p_shl (pair_of 1 0) (cast u32 (sub.wrap precision 1))) (pair_of 1 0)))]
            (if (ge (add.wrap e bias) all_exponent)
              (let
                [x
                  (the Dw
                    (p_shl (pair_of (cast u32 all_exponent) 0)
                      (cast u32 (sub.wrap precision 1))))]
                (pair_of (or (field sign low) (field x low))
                  (or (field sign high) (field x high))))
              (let
                [x
                  (the Dw
                    (p_shl (pair_of (cast u32 (add.wrap e bias)) 0)
                      (cast u32 (sub.wrap precision 1))))]
                (pair_of
                  (or (field sign low)
                    (or (field x low) (and (field q low) (field fraction low))))
                  (or (field sign high)
                    (or (field x high) (and (field q high) (field fraction high)))))))))))))

(defn __cap_i2f_i128_sf {:abi :c} [a (ptr Q)] u32
  (field (i2f (load a) true 24 127 32) low))

(defn __cap_i2f_u128_sf {:abi :c} [a (ptr Q)] u32
  (field (i2f (load a) false 24 127 32) low))

(defn __cap_i2f_i128_df {:abi :c} [a (ptr Q)] Dw
  (i2f (load a) true 53 1023 64))

(defn __cap_i2f_u128_df {:abi :c} [a (ptr Q)] Dw
  (i2f (load a) false 53 1023 64))
