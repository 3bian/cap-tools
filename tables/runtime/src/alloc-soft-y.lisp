;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(ns runtime.alloc_soft_y)

(record Desc {:private true, :repr :c} [base u64, top u64, perms u64, otype u64])

(record Own {:private true, :repr :c, :align 16} [a u64, d u64])

(def ^:private DATA_PERMS u64 0x40023)
(def ^:private HEAP u64 1048576)
(def ^{:mut true, :align 16, :private true} heap (array u8 1048576) (make (array u8 1048576)))
(def ^{:mut true, :private true} used u64 0)

(extern __cap_soft_desc {:abi :c} [base u64, top u64, perms u64, otype u64] u64)
(extern __cap_soft_revoke {:abi :c} [base u64, top u64] unit)
(extern __cap_soft_mask_of {:abi :c} [length u64] u64)

(defn trap_9 {:private true} [] never
  (unsafe {:safety "raises T09 as a trap block does: the code in t0, then ebreak"}
    (asm [] (addi t0 zero 9) (ebreak)))
  (unreachable))

(defn trap_2 {:private true} [] never
  (unsafe {:safety "raises T02 as a trap block does: the code in t0, then ebreak"}
    (asm [] (addi t0 zero 2) (ebreak)))
  (unreachable))

(defn bit_not {:private true} [v u64] u64
  (xor v (sub.wrap (the u64 0) 1)))

(defn take {:private true} [size u64, align u64] u64
  (let
    [align (the u64 (if (if (eq align 0) true (ne (and align (sub.wrap align 1)) 0)) 1 align)),
      base
      (the u64
        (unsafe {:safety "the heap's address as an integer, to align and bound the next block"}
          (cast u64 (addr-of (index heap 0))))),
      at
      (the u64
        (sub.wrap
          (and (add.wrap (add.wrap base used) (sub.wrap align 1)) (bit_not (sub.wrap align 1)))
          base))]
    (if (if (gt at HEAP) true (gt size (sub.wrap HEAP at))) (trap_9))
    (set! used (add.wrap at size))
    (add.wrap base at)))

(defn __cap_alloc {:abi :c} [size u64, align u64] Own
  (let [mask (the u64 (__cap_soft_mask_of size)),
      length (the u64 (and (add.wrap size (bit_not mask)) mask)),
      coarse (the u64 (add.wrap (bit_not mask) 1)),
      base (the u64 (take length (if (gt coarse align) coarse align)))]
    (make Own {:a base, :d (__cap_soft_desc base (add.wrap base length) DATA_PERMS 0)})))

(defn __cap_free {:abi :c} [o Own] unit
  (if (eq (field o d) 0) (trap_2))
  (unsafe
    {:safety
      "a non-zero descriptor of an owner is one `__cap_soft_desc` made: a live slot of the helpers' pool"}
    (let [d (the (ptr Desc) (cast (ptr Desc) (field o d)))]
      (if
        (if (ne (field o a) (field (deref d) base)) true
          (eq (and (field (deref d) perms) DATA_PERMS) 0))
        (trap_2))
      (__cap_soft_revoke (field (deref d) base) (field (deref d) top))
      (set! (field (deref d) perms) 0))))
