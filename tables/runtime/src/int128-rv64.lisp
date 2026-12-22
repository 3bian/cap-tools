;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(ns runtime.int128_rv64)

(record Tw {:private true, :repr :c} [low u64, high u64])

(defn ones {:private true} [] u64
  (sub.wrap (the u64 0) 1))

(defn bit_not {:private true} [v u64] u64
  (xor v (ones)))

(defn trap_5 {:private true} [] never
  (unsafe {:safety "raises T05 as a trap block does: the code in t0, then ebreak"}
    (asm [] (addi t0 zero 5) (ebreak)))
  (unreachable))

(defn pair_of {:private true} [low u64, high u64] Tw
  (make Tw {:low low, :high high}))

(defn negative {:private true} [x Tw] bool
  (lt (cast i64 (field x high)) 0))

(defn p_shl {:private true} [x Tw, n u32] Tw
  (if (ne (and n 64) 0)
    (pair_of 0 (shl.mask (field x low) (and n 63)))
    (if (eq (and n 63) 0)
      x
      (pair_of (shl.mask (field x low) n)
               (or (shl.mask (field x high) n) (shr.mask (field x low) (sub.wrap (the u32 64) n)))))))

(defn p_shr {:private true} [x Tw, n u32] Tw
  (if (ne (and n 64) 0)
    (pair_of (shr.mask (field x high) (and n 63)) 0)
    (if (eq (and n 63) 0)
      x
      (pair_of (or (shr.mask (field x low) n) (shl.mask (field x high) (sub.wrap (the u32 64) n)))
               (shr.mask (field x high) n)))))

(defn p_sar {:private true} [x Tw, n u32] Tw
  (let [h (the i64 (cast i64 (field x high)))]
    (if (ne (and n 64) 0)
      (pair_of (cast u64 (sar.mask h (and n 63))) (cast u64 (sar.mask h 63)))
      (if (eq (and n 63) 0)
        x
        (pair_of (or (shr.mask (field x low) n) (shl.mask (field x high) (sub.wrap (the u32 64) n)))
                 (cast u64 (sar.mask h n)))))))

(defn p_eq {:private true} [a Tw, b Tw] bool
  (if (eq (field a low) (field b low)) (eq (field a high) (field b high)) false))

(defn p_lt {:private true} [a Tw, b Tw] bool
  (if (ne (field a high) (field b high))
    (lt (field a high) (field b high))
    (lt (field a low) (field b low))))

(defn p_add {:private true} [a Tw, b Tw] Tw
  (let [low (the u64 (add.wrap (field a low) (field b low)))]
    (pair_of low (add.wrap (add.wrap (field a high) (field b high)) (if (lt low (field a low)) 1 0)))))

(defn p_sub {:private true} [a Tw, b Tw] Tw
  (pair_of (sub.wrap (field a low) (field b low))
           (sub.wrap (sub.wrap (field a high) (field b high)) (if (lt (field a low) (field b low)) 1 0))))

(defn p_negate {:private true} [a Tw] Tw
  (p_sub (pair_of 0 0) a))

(defn p_magnitude {:private true} [a Tw] Tw
  (if (negative a) (p_negate a) a))

(defn mul_wide {:private true} [a u64, b u64] Tw
  (let [m (the u64 #xffffffff),
        al (the u64 (and a m)), ah (the u64 (shr.mask a 32)),
        bl (the u64 (and b m)), bh (the u64 (shr.mask b 32)),
        ll (the u64 (mul.wrap al bl)), lh (the u64 (mul.wrap al bh)),
        hl (the u64 (mul.wrap ah bl)), hh (the u64 (mul.wrap ah bh)),
        mid (the u64 (add.wrap (add.wrap (shr.mask ll 32) (and lh m)) (and hl m)))]
    (pair_of (or (and ll m) (shl.mask mid 32))
             (add.wrap (add.wrap (add.wrap hh (shr.mask lh 32)) (shr.mask hl 32)) (shr.mask mid 32)))))

(record Product {:private true} [value Tw, fits bool])

(defn product {:private true} [a Tw, b Tw] Product
  (let [low (the Tw (mul_wide (field a low) (field b low))),
        cross1 (the Tw (mul_wide (field a high) (field b low))),
        cross2 (the Tw (mul_wide (field a low) (field b high))),
        sum (the u64 (add.wrap (field low high) (field cross1 low))),
        sum2 (the u64 (add.wrap sum (field cross2 low))),
        fits (the bool (if (if (ne (field a high) 0) (ne (field b high) 0) false)
                         false
                         (if (ne (field cross1 high) 0) false
                           (if (ne (field cross2 high) 0) false
                             (if (lt sum (field low high)) false (ge sum2 sum))))))]
    (make Product {:value (pair_of (field low low) sum2), :fits fits})))

(defn signed_product {:private true} [a Tw, b Tw] Product
  (let [minus (the bool (ne (negative a) (negative b))),
        p (the Product (product (p_magnitude a) (p_magnitude b))),
        m (the Tw (field p value)),
        top (the Tw (pair_of 0 (shl.mask (the u64 1) 63))),
        fits (the bool (if (field p fits)
                         (if minus (not (p_lt top m)) (p_lt m top))
                         false))]
    (make Product {:value (if minus (p_negate m) m), :fits fits})))

(record DivMod {:private true} [quotient Tw, remainder Tw])

(defn udivmod {:private true} [a Tw, b Tw] DivMod
  (if (if (eq (field a high) 0) (eq (field b high) 0) false)
    (make DivMod {:quotient (pair_of (div (field a low) (field b low)) 0),
                  :remainder (pair_of (rem (field a low) (field b low)) 0)})
    (let [^:mut x (the Tw a), ^:mut q (the Tw (pair_of 0 0)), ^:mut r (the Tw (pair_of 0 0)), ^:mut i (the u32 0)]
      (while (lt i 128)
        (set! r (p_shl r 1))
        (set! r (pair_of (or (field r low) (shr.mask (field x high) 63)) (field r high)))
        (set! x (p_shl x 1))
        (set! q (p_shl q 1))
        (if (not (p_lt r b))
          (begin
            (set! r (p_sub r b))
            (set! q (pair_of (or (field q low) 1) (field q high)))))
        (set! i (add.wrap i 1)))
      (make DivMod {:quotient q, :remainder r}))))

(defn sdiv {:private true} [a Tw, b Tw] Tw
  (let [q (the Tw (field (udivmod (p_magnitude a) (p_magnitude b)) quotient))]
    (if (ne (negative a) (negative b)) (p_negate q) q)))

(defn smod {:private true} [a Tw, b Tw] Tw
  (let [r (the Tw (field (udivmod (p_magnitude a) (p_magnitude b)) remainder))]
    (if (negative a) (p_negate r) r)))

(defn __ashlti3 {:abi :c} [a Tw, b i32] Tw
  (p_shl a (cast u32 b)))

(defn __lshrti3 {:abi :c} [a Tw, b i32] Tw
  (p_shr a (cast u32 b)))

(defn __ashrti3 {:abi :c} [a Tw, b i32] Tw
  (p_sar a (cast u32 b)))

(defn __udivti3 {:abi :c} [a Tw, b Tw] Tw
  (field (udivmod a b) quotient))

(defn __umodti3 {:abi :c} [a Tw, b Tw] Tw
  (field (udivmod a b) remainder))

(defn __divti3 {:abi :c} [a Tw, b Tw] Tw
  (sdiv a b))

(defn __modti3 {:abi :c} [a Tw, b Tw] Tw
  (smod a b))

(defn __cap_mul_trap_u128 {:abi :c} [a Tw, b Tw] Tw
  (let [p (the Product (product a b))]
    (if (not (field p fits)) (trap_5))
    (field p value)))

(defn __cap_mul_trap_i128 {:abi :c} [a Tw, b Tw] Tw
  (let [p (the Product (signed_product a b))]
    (if (not (field p fits)) (trap_5))
    (field p value)))

(defn __cap_mul_sat_u128 {:abi :c} [a Tw, b Tw] Tw
  (let [p (the Product (product a b))]
    (if (field p fits) (field p value) (pair_of (ones) (ones)))))

(defn __cap_mul_sat_i128 {:abi :c} [a Tw, b Tw] Tw
  (let [p (the Product (signed_product a b))]
    (if (field p fits)
      (field p value)
      (if (ne (negative a) (negative b))
        (pair_of 0 (shl.mask (the u64 1) 63))
        (pair_of (ones) (shr.mask (ones) 1))))))
