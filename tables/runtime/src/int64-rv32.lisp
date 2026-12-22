;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(ns runtime.int64_rv32)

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
      (pair_of (or (shr.mask (field x low) n) (shl.mask (field x high) (sub.wrap (the u32 32) n)))
               (shr.mask (field x high) n)))))

(defn p_sar {:private true} [x Dw, n u32] Dw
  (let [h (the i32 (cast i32 (field x high)))]
    (if (ne (and n 32) 0)
      (pair_of (cast u32 (sar.mask h (and n 31))) (cast u32 (sar.mask h 31)))
      (if (eq (and n 31) 0)
        x
        (pair_of (or (shr.mask (field x low) n) (shl.mask (field x high) (sub.wrap (the u32 32) n)))
                 (cast u32 (sar.mask h n)))))))

(defn p_eq {:private true} [a Dw, b Dw] bool
  (if (eq (field a low) (field b low)) (eq (field a high) (field b high)) false))

(defn p_lt {:private true} [a Dw, b Dw] bool
  (if (ne (field a high) (field b high))
    (lt (field a high) (field b high))
    (lt (field a low) (field b low))))

(defn p_add {:private true} [a Dw, b Dw] Dw
  (let [low (the u32 (add.wrap (field a low) (field b low)))]
    (pair_of low (add.wrap (add.wrap (field a high) (field b high)) (if (lt low (field a low)) 1 0)))))

(defn p_sub {:private true} [a Dw, b Dw] Dw
  (pair_of (sub.wrap (field a low) (field b low))
           (sub.wrap (sub.wrap (field a high) (field b high)) (if (lt (field a low) (field b low)) 1 0))))

(defn p_negate {:private true} [a Dw] Dw
  (p_sub (pair_of 0 0) a))

(defn p_magnitude {:private true} [a Dw] Dw
  (if (negative a) (p_negate a) a))

(defn mul_wide {:private true} [a u32, b u32] Dw
  (let [m (the u32 #xffff),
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
    (let [^:mut x (the Dw a), ^:mut q (the Dw (pair_of 0 0)), ^:mut r (the Dw (pair_of 0 0)), ^:mut i (the u32 0)]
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

(defn __ashldi3 {:abi :c} [a Dw, b i32] Dw
  (p_shl a (cast u32 b)))

(defn __lshrdi3 {:abi :c} [a Dw, b i32] Dw
  (p_shr a (cast u32 b)))

(defn __ashrdi3 {:abi :c} [a Dw, b i32] Dw
  (p_sar a (cast u32 b)))

(defn __udivdi3 {:abi :c} [a Dw, b Dw] Dw
  (field (udivmod a b) quotient))

(defn __umoddi3 {:abi :c} [a Dw, b Dw] Dw
  (field (udivmod a b) remainder))

(defn __divdi3 {:abi :c} [a Dw, b Dw] Dw
  (sdiv a b))

(defn __moddi3 {:abi :c} [a Dw, b Dw] Dw
  (smod a b))

(defn __cap_mul_trap_u64 {:abi :c} [a Dw, b Dw] Dw
  (let [p (the Product (product a b))]
    (if (not (field p fits)) (trap_5))
    (field p value)))

(defn __cap_mul_trap_i64 {:abi :c} [a Dw, b Dw] Dw
  (let [p (the Product (signed_product a b))]
    (if (not (field p fits)) (trap_5))
    (field p value)))

(defn __cap_mul_sat_u64 {:abi :c} [a Dw, b Dw] Dw
  (let [p (the Product (product a b))]
    (if (field p fits) (field p value) (pair_of (ones) (ones)))))

(defn __cap_mul_sat_i64 {:abi :c} [a Dw, b Dw] Dw
  (let [p (the Product (signed_product a b))]
    (if (field p fits)
      (field p value)
      (if (ne (negative a) (negative b))
        (pair_of 0 (shl.mask (the u32 1) 31))
        (pair_of (ones) (shr.mask (ones) 1))))))
