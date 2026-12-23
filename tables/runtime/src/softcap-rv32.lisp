;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(ns runtime.softcap_cheriot)

(record Desc {:private true, :repr :c} [base u32, top u32, perms u32, otype u32])

(record Cap {:private true, :repr :c, :align 8} [a u32, d u32])

(def ^:private SEALED u32 0x80000000)
(def ^:private P_GL u32 0x1)
(def ^:private P_LG u32 0x2)
(def ^:private P_SD u32 0x4)
(def ^:private P_LM u32 0x8)
(def ^:private P_SL u32 0x10)
(def ^:private P_LD u32 0x20)
(def ^:private P_MC u32 0x40)
(def ^:private P_SR u32 0x80)
(def ^:private P_EX u32 0x100)
(def ^:private P_US u32 0x200)
(def ^:private P_SE u32 0x400)
(def ^:private P_U0 u32 0x800)

(def ^:private POOL usize 1024)
(def ^{:mut true, :private true} pool (array Desc 1024) (make (array Desc 1024)))
(def ^{:mut true, :private true} used usize 0)
(def ^{:mut true, :private true} revoked (array u32 2048) (make (array u32 2048)))
(def ^{:mut true, :private true} nrevoked usize 0)

(defn trap_99 {:private true} [] never
  (unsafe {:safety "raises T99 as a trap block does: the code in t0, then ebreak"}
    (asm [] (addi t0 zero 99) (ebreak)))
  (unreachable))

(defn trap_9 {:private true} [] never
  (unsafe {:safety "raises T09 as a trap block does: the code in t0, then ebreak"}
    (asm [] (addi t0 zero 9) (ebreak)))
  (unreachable))

(defn trap_3 {:private true} [] never
  (unsafe {:safety "raises T03 as a trap block does: the code in t0, then ebreak"}
    (asm [] (addi t0 zero 3) (ebreak)))
  (unreachable))

(defn all_ones {:private true} [] u32
  (sub.wrap (the u32 0) 1))

(defn bit_not {:private true} [v u32] u32
  (xor v (all_ones)))

(defn pool_address {:private true} [] u32
  (unsafe
    {:safety
      "the address of a global, taken as an integer to name a descriptor; never dereferenced as one"}
    (cast u32 (addr-of (index pool 0)))))

(defn slot {:private true} [d u32] usize
  (cast usize (div.trap (sub.wrap d (pool_address)) 16)))

(defn d_base {:private true} [d u32] u32 (field (index pool (slot d)) base))

(defn d_top {:private true} [d u32] u32 (field (index pool (slot d)) top))

(defn d_perms {:private true} [d u32] u32 (field (index pool (slot d)) perms))

(defn d_otype {:private true} [d u32] u32 (field (index pool (slot d)) otype))

(defn __cap_soft_desc {:abi :c} [base u32, top u32, perms u32, otype u32] u32
  (if (eq used POOL) (trap_99))
  (let [i (the usize used)]
    (set! used (add.wrap used 1))
    (set! (index pool i)
      (make Desc {:base base, :top top,
          :perms (or perms (if (ne otype 0) SEALED 0)), :otype otype}))
    (add.wrap (pool_address) (mul.wrap (cast u32 i) 16))))

(defn __cap_soft_revoke {:abi :c} [base u32, top u32] unit
  (let [^:mut i (the usize 0), ^:mut joined (the bool false)]
    (while (if (not joined) (lt i nrevoked) false)
      (if (eq base (index revoked (add.wrap (mul.wrap i 2) 1)))
        (begin
          (set! (index revoked (add.wrap (mul.wrap i 2) 1)) top)
          (set! joined true))
        (if (eq top (index revoked (mul.wrap i 2)))
          (begin
            (set! (index revoked (mul.wrap i 2)) base)
            (set! joined true))))
      (set! i (add.wrap i 1)))
    (if (not joined)
      (begin
        (if (eq nrevoked POOL) (trap_9))
        (set! (index revoked (mul.wrap nrevoked 2)) base)
        (set! (index revoked (add.wrap (mul.wrap nrevoked 2) 1)) top)
        (set! nrevoked (add.wrap nrevoked 1))))))

(defn is_revoked {:private true} [a u32] bool
  (let [^:mut i (the usize 0), ^:mut found (the bool false)]
    (while (if (not found) (lt i nrevoked) false)
      (if
        (if (ge a (index revoked (mul.wrap i 2)))
          (lt a (index revoked (add.wrap (mul.wrap i 2) 1))) false)
        (set! found true))
      (set! i (add.wrap i 1)))
    found))

(defn bit_length {:private true} [v u64] u32
  (let [^:mut n (the u32 0), ^:mut x (the u64 v)]
    (while (ne x 0)
      (set! n (add.wrap n 1))
      (set! x (shr.mask x 1)))
    n))

(defn __cap_soft_mask_of {:abi :c} [length u32] u32
  (let [len (the u64 (cast u64 length)),
      ^:mut e (the u32 (bit_length (shr.mask len 9)))]
    (if (gt e 14) (set! e 24))
    (let [^:mut t (the u64 (and (shr.mask len e) 0x3ff))]
      (if (ne (and len (sub.wrap (shl.mask (the u64 1) e) 1)) 0) (set! t (add.wrap t 1)))
      (if (gt t 0x1ff) (set! e (if (lt e 14) (add.wrap e 1) 24)))
      (cast u32 (shl.mask (sub.wrap (the u64 0) 1) e)))))

(defn __cap_soft_mask {:abi :c} [length u32] u32
  (__cap_soft_mask_of length))

(defn has {:private true} [p u32, bit u32] bool
  (ne (and p bit) 0))

(defn bit_if {:private true} [yes bool, bit u32] u32
  (if yes bit 0))

(defn legalise {:private true} [p u32] u32
  (let [ex (the bool (has p P_EX)), sr (the bool (has p P_SR)), mc (the bool (has p P_MC)),
      ld (the bool (has p P_LD)), sl (the bool (has p P_SL)), lm (the bool (has p P_LM)),
      sd (the bool (has p P_SD)), lg (the bool (has p P_LG)),
      out (the u32 (and p P_GL))]
    (if (if ex (if ld mc false) false)
      (or out
        (or (or P_EX (or P_LD P_MC))
          (or (bit_if sr P_SR) (or (bit_if lm P_LM) (bit_if lg P_LG)))))
      (if (if ld (if mc sd false) false)
        (or out
          (or (or P_LD (or P_MC P_SD))
            (or (bit_if sl P_SL) (or (bit_if lm P_LM) (bit_if lg P_LG)))))
        (if (if ld mc false)
          (or out (or (or P_LD P_MC) (or (bit_if lm P_LM) (bit_if lg P_LG))))
          (if (if sd mc false)
            (or out (or P_SD P_MC))
            (if (if ld true sd)
              (or out (or (bit_if ld P_LD) (bit_if sd P_SD)))
              (or out (and p (or P_U0 (or P_SE P_US)))))))))))

(defn sealed {:private true} [d u32] bool
  (if (ne d 0) (ne (and (d_perms d) SEALED) 0) false))

(defn perms_of {:private true} [d u32] u32
  (if (ne d 0) (and (d_perms d) (bit_not SEALED)) 0))

(defn untagged {:private true} [c Cap] Cap
  (make Cap {:a (field c a), :d 0}))

(record Mantissas {:private true} [bm u64, tm u64])

(record Bounds {:private true} [base u64, top u64])

(defn cheriot_mantissas {:private true} [base u64, top u64, e u32] Mantissas
  (let [low (the u64 (sub.wrap (shl.mask (the u64 1) e) 1)),
      ^:mut tm (the u64 (and (shr.mask top e) 0x3ff))]
    (if (ne (and top low) 0) (set! tm (and (add.wrap tm 1) 0x3ff)))
    (make Mantissas {:bm (and (shr.mask base e) 0x3ff), :tm tm})))

(defn cheriot_bounds {:private true} [b u64, t u64, e u32, a u32] Bounds
  (let [address (the u64 (cast u64 a)),
      ah (the u32 (if (lt (and (shr.mask address e) 0x1ff) b) 1 0)),
      th (the u32 (if (lt t b) 1 0)),
      atop (the u32 (cast u32 (shr.mask address (add.wrap e 9)))),
      bu (the u32 (sub.wrap atop ah)),
      tu (the u32 (sub.wrap (add.wrap atop th) ah))]
    (make Bounds
      {:base (and (or (shl.mask (cast u64 bu) (add.wrap e 9)) (shl.mask b e)) 0xffffffff),
        :top (and (or (shl.mask (cast u64 tu) (add.wrap e 9)) (shl.mask t e)) 0x1ffffffff)})))

(defn representable {:private true} [base u32, top_word u32, a u32] bool
  (let [length (the u32 (sub.wrap top_word base)),
      eb (the u64 (cast u64 base)),
      top (the u64 (add.wrap (cast u64 base) (cast u64 length))),
      le (the u32 (bit_length (cast u64 (shr.mask length 9)))),
      ^:mut e (the u32 (if (gt le 14) 24 le)),
      ^:mut m (the Mantissas (cheriot_mantissas eb top (if (gt le 14) 24 le)))]
    (if (gt (and (sub.wrap (field m tm) (field m bm)) 0x3ff) 0x1ff)
      (begin
        (set! e (if (lt e 14) (add.wrap e 1) 24))
        (set! m (cheriot_mantissas eb top e))))
    (let [b (the u64 (and (field m bm) 0x1ff)),
        t (the u64 (and (field m tm) 0x1ff)),
        first (the Bounds (cheriot_bounds b t e base)),
        second (the Bounds (cheriot_bounds b t e a))]
      (if (eq (field first base) (field second base)) (eq (field first top) (field second top))
        false))))

(defn __cap_soft_set_address {:abi :c} [c Cap, a u32] Cap
  (let [d (the u32 (field c d)),
      moved (the Cap (make Cap {:a a, :d d}))]
    (if (if (ne d 0)
        (if (sealed d)
          true
          (if (ge (d_top d) (d_base d)) (not (representable (d_base d) (d_top d) a)) false))
        false)
      (untagged moved)
      moved)))

(defn __cap_soft_narrow {:abi :c} [c Cap, length u32] Cap
  (let [d (the u32 (field c d)),
      top (the u32 (add.wrap (field c a) length))]
    (if (if (eq d 0) true
        (if (sealed d) true
          (if (lt top (field c a)) true
            (if (lt (field c a) (d_base d)) true (gt top (d_top d))))))
      (untagged c)
      (make Cap {:a (field c a), :d (__cap_soft_desc (field c a) top (d_perms d) 0)}))))

(defn __cap_soft_narrow_round {:abi :c} [c Cap, length u32] Cap
  (let [d (the u32 (field c d)),
      top (the u32 (add.wrap (field c a) length))]
    (if (if (eq d 0) true
        (if (sealed d) true
          (if (lt top (field c a)) true
            (if (lt (field c a) (d_base d)) true (gt top (d_top d))))))
      (untagged c)
      (let [^:mut m (the u32 (__cap_soft_mask_of length)),
          ^:mut b (the u32 0),
          ^:mut t (the u32 0),
          ^:mut settled (the bool false)]
        (while (not settled)
          (set! b (and (field c a) m))
          (set! t (and (add.wrap top (bit_not m)) m))
          (let [m2 (the u32 (__cap_soft_mask_of (sub.wrap t b)))]
            (if (eq m2 m) (set! settled true) (set! m m2))))
        (make Cap {:a (field c a), :d (__cap_soft_desc b t (d_perms d) 0)})))))

(defn __cap_soft_derive {:abi :c} [root Cap, address u32, length u32] Cap
  (__cap_soft_narrow (make Cap {:a address, :d (field root d)}) length))

(defn __cap_soft_restrict {:abi :c} [c Cap, keep u32] Cap
  (let [d (the u32 (field c d))]
    (if (eq d 0)
      c
      (let [p (the u32 (perms_of d)),
          np (the u32 (legalise (and p keep)))]
        (if (if (sealed d) (ne (and (or keep P_GL) 0xfff) 0xfff) false)
          (untagged c)
          (make Cap
            {:a (field c a), :d (__cap_soft_desc (d_base d) (d_top d) np (d_otype d))}))))))

(defn __cap_soft_base {:abi :c} [c Cap] u32
  (if (ne (field c d) 0) (d_base (field c d)) 0))

(defn __cap_soft_top {:abi :c} [c Cap] u32
  (if (ne (field c d) 0) (d_top (field c d)) 0))

(defn __cap_soft_length {:abi :c} [c Cap] u32
  (if (ne (field c d) 0) (sub.wrap (d_top (field c d)) (d_base (field c d))) 0))

(defn __cap_soft_perms {:abi :c} [c Cap] u32
  (perms_of (field c d)))

(defn __cap_soft_type {:abi :c} [c Cap] u32
  (if (ne (field c d) 0) (d_otype (field c d)) 0))

(defn __cap_soft_equal {:abi :c} [a Cap, b Cap] u32
  (let [da (the u32 (field a d)), db (the u32 (field b d))]
    (if (if (ne (field a a) (field b a)) true (ne (eq da 0) (eq db 0)))
      0
      (if (eq da 0)
        1
        (if (if (eq (d_base da) (d_base db))
            (if (eq (d_top da) (d_top db))
              (if (eq (d_perms da) (d_perms db)) (eq (d_otype da) (d_otype db)) false)
              false)
            false)
          1
          0)))))

(defn __cap_soft_subset {:abi :c} [a Cap, b Cap] u32
  (let [da (the u32 (field a d)), db (the u32 (field b d))]
    (if (if (eq da 0) true (eq db 0))
      0
      (if (if (ge (d_base db) (d_base da))
          (if (le (d_top db) (d_top da)) (eq (and (perms_of db) (bit_not (perms_of da))) 0)
            false)
          false)
        1
        0))))

(defn __cap_soft_seal {:abi :c} [c Cap, key Cap] Cap
  (let [d (the u32 (field c d)), k (the u32 (field key d)), ka (the u32 (field key a))]
    (if (if (eq d 0) true (sealed d))
      (untagged c)
      (let [otype_ok (the bool (if (has (perms_of d) P_EX)
              (if (ge ka 1) (le ka 7) false)
              (if (gt ka 8) (le ka 15) false)))]
        (if (if (eq k 0) true
            (if (sealed k) true
              (if (not (has (perms_of k) P_SE)) true
                (if (lt ka (d_base k)) true
                  (if (ge ka (d_top k)) true (not otype_ok))))))
          (untagged c)
          (make Cap
            {:a (field c a), :d (__cap_soft_desc (d_base d) (d_top d) (perms_of d) ka)}))))))

(defn __cap_soft_seal_entry {:abi :c} [c Cap] Cap
  (let [d (the u32 (field c d))]
    (if (if (eq d 0) true (sealed d))
      (untagged c)
      (make Cap {:a (field c a), :d (__cap_soft_desc (d_base d) (d_top d) (perms_of d) 1)}))))

(defn __cap_soft_unseal {:abi :c} [c Cap, key Cap] Cap
  (let [d (the u32 (field c d)), k (the u32 (field key d))]
    (if (if (eq d 0) true (if (not (sealed d)) true (if (eq k 0) true (sealed k))))
      (untagged c)
      (if (if (not (has (perms_of k) P_US)) true
          (if (lt (d_otype d) (d_base k)) true (ge (d_otype d) (d_top k))))
        (untagged c)
        (let
          [p
            (the u32
              (if (has (perms_of k) P_GL) (perms_of d) (and (perms_of d) (bit_not P_GL))))]
          (make Cap {:a (field c a), :d (__cap_soft_desc (d_base d) (d_top d) p 0)}))))))

(defn __cap_soft_load_filter {:abi :c} [c Cap, auth u32] Cap
  (let [d (the u32 (field c d))]
    (if (eq d 0)
      c
      (let [ap (the u32 (perms_of auth)), s (the bool (sealed d))]
        (if (not (has ap P_MC))
          (untagged c)
          (let [^:mut p (the u32 (perms_of d))]
            (if (not (has ap P_LG))
              (begin
                (set! p (and p (bit_not P_GL)))
                (if (not s) (set! p (and p (bit_not P_LG))))))
            (if (if (not (has ap P_LM)) (not s) false)
              (set! p (and p (bit_not (or P_SD P_LM)))))
            (if (if (eq (and p (or P_SE (or P_US P_U0))) 0) (is_revoked (d_base d)) false)
              (untagged c)
              (if (ne p (perms_of d))
                (make Cap
                  {:a (field c a),
                    :d (__cap_soft_desc (d_base d) (d_top d) (legalise p) (d_otype d))})
                c))))))))

(defn __cap_soft_store_filter {:abi :c} [c Cap, auth u32] Cap
  (if (eq (field c d) 0)
    c
    (let [ap (the u32 (perms_of auth))]
      (if (not (has ap P_MC)) (trap_3))
      (if (if (not (has (perms_of (field c d)) P_GL)) (not (has ap P_SL)) false)
        (untagged c)
        c))))

(defn __cap_soft_load_filter_at {:abi :c} [at (ptr Cap), auth u32] unit
  (unsafe
    {:safety "`at` is a capability slot the soft lowering passes, valid for a read and a write"}
    (set! (deref at) (__cap_soft_load_filter (deref at) auth))))

(defn __cap_soft_store_filter_at {:abi :c} [at (ptr Cap), auth u32] unit
  (unsafe
    {:safety "`at` is a capability slot the soft lowering passes, valid for a read and a write"}
    (set! (deref at) (__cap_soft_store_filter (deref at) auth))))

(defn __cap_soft_root {:abi :c} [base u32, length u32, perms u32, otype u32] u32
  (let [^:mut i (the usize 0), ^:mut found (the u32 0)]
    (while (if (eq found 0) (lt i used) false)
      (let [e (the Desc (index pool i))]
        (if (if (eq (field e base) base)
            (if (eq (field e top) (add.wrap base length))
              (if (eq (field e otype) otype) (eq (and (field e perms) (bit_not SEALED)) perms)
                false)
              false)
            false)
          (set! found (add.wrap (pool_address) (mul.wrap (cast u32 i) 16)))))
      (set! i (add.wrap i 1)))
    (if (ne found 0) found (__cap_soft_desc base (add.wrap base length) perms otype))))
