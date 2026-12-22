;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(ns runtime.softcap_y)

(record Desc {:private true, :repr :c} [base u64, top u64, perms u64, otype u64])
(record Cap {:private true, :repr :c, :align 16} [a u64, d u64])

(def ^:private SEALED u64 #x8000000000000000)
(def ^:private P_W u64 #x1)
(def ^:private P_LM u64 #x2)
(def ^:private P_C u64 #x20)
(def ^:private P_ASR u64 #x10000)
(def ^:private P_X u64 #x20000)
(def ^:private P_R u64 #x40000)

(def ^:private POOL usize 1024)
(def ^{:mut true, :private true} pool (array Desc 1024) (make (array Desc 1024)))
(def ^{:mut true, :private true} used usize 0)
(def ^{:mut true, :private true} revoked (array u64 128) (make (array u64 128)))
(def ^{:mut true, :private true} nrevoked usize 0)

(defn trap_99 {:private true} [] never
  (unsafe {:safety "raises T99 as a trap block does: the code in t0, then ebreak"}
    (asm [] (addi t0 zero 99) (ebreak)))
  (unreachable))

(defn all_ones {:private true} [] u64
  (sub.wrap (the u64 0) 1))

(defn bit_not {:private true} [v u64] u64
  (xor v (all_ones)))

(defn pool_address {:private true} [] u64
  (unsafe {:safety "the address of a global, taken as an integer to name a descriptor; never dereferenced as one"}
    (cast u64 (addr-of (index pool 0)))))

(defn slot {:private true} [d u64] usize
  (cast usize (div.trap (sub.wrap d (pool_address)) 32)))

(defn d_base {:private true} [d u64] u64 (field (index pool (slot d)) base))
(defn d_top {:private true} [d u64] u64 (field (index pool (slot d)) top))
(defn d_perms {:private true} [d u64] u64 (field (index pool (slot d)) perms))
(defn d_otype {:private true} [d u64] u64 (field (index pool (slot d)) otype))

(defn __cap_soft_desc {:abi :c} [base u64, top u64, perms u64, otype u64] u64
  (if (eq used POOL) (trap_99))
  (let [i (the usize used)]
    (set! used (add.wrap used 1))
    (set! (index pool i)
          (make Desc {:base base, :top top,
                      :perms (or perms (if (ne otype 0) SEALED 0)), :otype otype}))
    (add.wrap (pool_address) (mul.wrap (cast u64 i) 32))))

(defn __cap_soft_revoke {:abi :c} [base u64, top u64] unit
  (if (lt nrevoked 64)
    (begin
      (set! (index revoked (mul.wrap nrevoked 2)) base)
      (set! (index revoked (add.wrap (mul.wrap nrevoked 2) 1)) top)
      (set! nrevoked (add.wrap nrevoked 1)))))

(defn bit_length {:private true} [v u64] u32
  (let [^:mut n (the u32 0), ^:mut x (the u64 v)]
    (while (ne x 0)
      (set! n (add.wrap n 1))
      (set! x (shr.mask x 1)))
    n))

(defn bit_length_128 {:private true} [v u128] u32
  (let [^:mut n (the u32 0), ^:mut x (the u128 v)]
    (while (ne x 0)
      (set! n (add.wrap n 1))
      (set! x (shr.mask x 1)))
    n))

(defn __cap_soft_mask_of {:abi :c} [length u64] u64
  (if (lt length 4096)
    (all_ones)
    (let [^:mut e (the u32 (sub.wrap (bit_length length) 13))]
      (let [align (the u32 (add.wrap e 3)),
            rounded (the u64 (and (add.wrap length (sub.wrap (shl.mask (the u64 1) align) 1))
                                  (shl.mask (all_ones) align)))]
        (if (gt (bit_length rounded) (add.wrap e 13)) (set! e (add.wrap e 1)))
        (shl.mask (all_ones) (add.wrap e 3))))))

(defn __cap_soft_mask {:abi :c} [length u64] u64
  (__cap_soft_mask_of length))

(defn legalise {:private true} [perms u64] u64
  (let [^:mut p (the u64 perms)]
    (if (eq (and p (or P_R P_W)) 0) (set! p (and p (bit_not P_C))))
    (if (not (if (ne (and p P_C) 0) (ne (and p P_R) 0) false)) (set! p (and p (bit_not P_LM))))
    (if (eq (and p P_X) 0) (set! p (and p (bit_not P_ASR))))
    p))

(defn sealed {:private true} [d u64] bool
  (if (ne d 0) (ne (and (d_perms d) SEALED) 0) false))

(defn perms_of {:private true} [d u64] u64
  (if (ne d 0) (and (d_perms d) (bit_not SEALED)) 0))

(defn untagged {:private true} [c Cap] Cap
  (make Cap {:a (field c a), :d 0}))

(record Fields {:private true} [bottom u64, top u64, exponent i64, internal bool])
(record Bounds {:private true} [ok bool, base u64, top u128])

(defn y_pack {:private true} [f Fields] u64
  (let [^:mut top_low (the u64 (and (field f top) 7)),
            ^:mut bottom_low (the u64 (and (field f bottom) 7))]
    (if (field f internal)
      (let [encoded (the u64 (and (cast u64 (cast u32 (sub.wrap (the i64 52) (field f exponent)))) #x3f))]
        (set! top_low (shr.mask encoded 3))
        (set! bottom_low (and encoded 7))))
    (or (shl.mask (if (field f internal) (the u64 0) (the u64 1)) 26)
        (or (shl.mask (and (shr.mask (field f top) 3) #x1ff) 17)
            (or (shl.mask top_low 14)
                (or (shl.mask (and (shr.mask (field f bottom) 3) #x7ff) 3) bottom_low))))))

(defn y_unpack {:private true} [m u64] Fields
  (let [^:mut internal (the bool (eq (and (shr.mask m 26) 1) 0)),
            ^:mut top_low (the u64 (and (shr.mask m 14) 7)),
            ^:mut bottom_low (the u64 (and m 7)),
            ^:mut exponent (the i64 0)]
    (if internal
      (begin
        (set! exponent (sub.wrap (the i64 52) (cast i64 (or (shl.mask top_low 3) bottom_low))))
        (set! top_low 0)
        (set! bottom_low 0)))
    (let [top (the u64 (or (shl.mask (and (shr.mask m 17) #x1ff) 3) top_low)),
          bottom (the u64 (or (shl.mask (and (shr.mask m 3) #x7ff) 3) bottom_low)),
          carry (the u64 (if (lt top (and bottom #xfff)) 1 0)),
          top_high (the u64 (and (add.wrap (add.wrap (shr.mask bottom 12) carry) (if internal 1 0)) 3))]
      (make Fields {:bottom bottom, :top (or (shl.mask top_high 12) top),
                    :exponent exponent, :internal internal}))))

(defn y_bounds {:private true} [f Fields, a u64] Bounds
  (if (if (field f internal)
        (if (if (eq (field f exponent) 52) (ne (field f bottom) 0) false)
          true
          (if (if (eq (field f exponent) 51) (ne (and (shr.mask (field f bottom) 13) 1) 0) false)
            true
            (lt (field f exponent) 0)))
        false)
    (make Bounds {:ok false, :base 0, :top 0})
    (let [e (the u32 (cast u32 (field f exponent))),
          address (the u128 (cast u128 a)),
          middle (the u64 (and (cast u64 (shr.mask address e)) #x3fff)),
          representable (the u64 (and (sub.wrap (field f bottom) 4096) #x3fff)),
          address_high (the i128 (if (lt middle representable) 1 0)),
          cb (the i128 (sub.wrap (if (lt (field f bottom) representable) (the i128 1) (the i128 0)) address_high)),
          ct (the i128 (sub.wrap (if (lt (field f top) representable) (the i128 1) (the i128 0)) address_high)),
          address_top (the i128 (cast i128 (shr.mask address (add.wrap e 14)))),
          mask (the u128 (sub.wrap (shl.mask (the u128 1) 65) 1)),
          b (the u128 (and (or (shl.mask (cast u128 (add.wrap address_top cb)) (add.wrap e 14))
                               (shl.mask (cast u128 (field f bottom)) e))
                           mask))]
      (let [^:mut t (the u128 (and (or (shl.mask (cast u128 (add.wrap address_top ct)) (add.wrap e 14))
                                     (shl.mask (cast u128 (field f top)) e))
                                 mask))]
        (let [base_high (the u128 (and (shr.mask b 63) 1)),
              top_high (the u128 (and (shr.mask t 63) 3))]
          (if (if (lt (field f exponent) 51) (gt (and (sub.wrap top_high base_high) 3) 1) false)
            (set! t (xor t (shl.mask (the u128 1) 64))))
          (make Bounds {:ok true, :base (cast u64 b), :top t}))))))

(defn representable {:private true} [base u64, top_word u64, a u64] bool
  (let [eb (the u128 (cast u128 base)),
        top (the u128 (cast u128 top_word)),
        length (the u128 (and (sub.wrap top eb) (sub.wrap (shl.mask (the u128 1) 65) 1))),
        leading (the i64 (sub.wrap (sub.wrap (the i64 64) (cast i64 (bit_length (cast u64 (shr.mask length 13))))) 12))]
    (let [^:mut exponent (the i64 (sub.wrap (the i64 52) leading)),
              ^:mut bottom (the u64 (and base #x3fff)),
              ^:mut top_bits (the u64 (and (cast u64 top) #x3fff)),
              ^:mut increment (the bool false)]
      (let [internal (the bool (if (ne exponent 0) true (eq (and (shr.mask length 12) 1) 1)))]
        (if internal
          (let [shift (the u32 (add.wrap (cast u32 exponent) 3)),
                low (the u128 (sub.wrap (shl.mask (the u128 1) shift) 1))]
            (let [^:mut sb (the u64 (and (cast u64 (shr.mask eb shift)) #x7ff)),
                      ^:mut st (the u64 (and (cast u64 (shr.mask top shift)) #x7ff)),
                      ^:mut lost_top (the bool (ne (and top low) 0))]
              (if lost_top (set! st (and (add.wrap st 1) #x7ff)))
              (if (ne (and (shr.mask (and (sub.wrap st sb) #x7ff) 10) 1) 0)
                (begin
                  (set! increment true)
                  (set! lost_top (if lost_top true (ne (and st 1) 0)))
                  (set! sb (and (cast u64 (shr.mask eb (add.wrap shift 1))) #x7ff))
                  (set! st (and (add.wrap (and (cast u64 (shr.mask top (add.wrap shift 1))) #x7ff)
                                          (if lost_top 1 0))
                                #x7ff))))
              (set! bottom (shl.mask sb 3))
              (set! top_bits (shl.mask st 3)))))
        (if increment
          (set! exponent (if (lt exponent 52) (add.wrap exponent 1) (the i64 -11))))
        (let [f (the Fields (y_unpack (y_pack (make Fields {:bottom bottom, :top top_bits,
                                                             :exponent exponent, :internal internal})))),
              first (the Bounds (y_bounds f base)),
              second (the Bounds (y_bounds f a))]
          (if (if (field first ok) (field second ok) false)
            (if (eq (field first base) (field second base)) (eq (field first top) (field second top)) false)
            false))))))

(defn __cap_soft_set_address {:abi :c} [c Cap, a u64] Cap
  (let [d (the u64 (field c d)),
        moved (the Cap (make Cap {:a a, :d d}))]
    (if (if (ne d 0)
          (if (sealed d)
            true
            (if (ge (d_top d) (d_base d)) (not (representable (d_base d) (d_top d) a)) false))
          false)
      (untagged moved)
      moved)))

(defn __cap_soft_narrow {:abi :c} [c Cap, length u64] Cap
  (let [d (the u64 (field c d)),
        top (the u64 (add.wrap (field c a) length))]
    (if (if (eq d 0) true
          (if (sealed d) true
            (if (lt top (field c a)) true
              (if (lt (field c a) (d_base d)) true (gt top (d_top d))))))
      (untagged c)
      (make Cap {:a (field c a), :d (__cap_soft_desc (field c a) top (d_perms d) 0)}))))

(defn __cap_soft_narrow_round {:abi :c} [c Cap, length u64] Cap
  (let [d (the u64 (field c d)),
        top (the u64 (add.wrap (field c a) length))]
    (if (if (eq d 0) true
          (if (sealed d) true
            (if (lt top (field c a)) true
              (if (lt (field c a) (d_base d)) true (gt top (d_top d))))))
      (untagged c)
      (let [^:mut m (the u64 (__cap_soft_mask_of length)),
                ^:mut b (the u64 0),
                ^:mut t (the u64 0),
                ^:mut settled (the bool false)]
        (while (not settled)
          (set! b (and (field c a) m))
          (set! t (and (add.wrap top (bit_not m)) m))
          (let [m2 (the u64 (__cap_soft_mask_of (sub.wrap t b)))]
            (if (eq m2 m) (set! settled true) (set! m m2))))
        (make Cap {:a (field c a), :d (__cap_soft_desc b t (d_perms d) 0)})))))

(defn __cap_soft_derive {:abi :c} [root Cap, address u64, length u64] Cap
  (__cap_soft_narrow (make Cap {:a address, :d (field root d)}) length))

(defn __cap_soft_restrict {:abi :c} [c Cap, keep u64] Cap
  (let [d (the u64 (field c d))]
    (if (eq d 0)
      c
      (let [p (the u64 (perms_of d)),
            np (the u64 (legalise (and p keep)))]
        (if (if (sealed d) (ne np p) false)
          (untagged c)
          (make Cap {:a (field c a), :d (__cap_soft_desc (d_base d) (d_top d) np (d_otype d))}))))))

(defn __cap_soft_base {:abi :c} [c Cap] u64
  (if (ne (field c d) 0) (d_base (field c d)) 0))
(defn __cap_soft_top {:abi :c} [c Cap] u64
  (if (ne (field c d) 0) (d_top (field c d)) 0))
(defn __cap_soft_length {:abi :c} [c Cap] u64
  (if (ne (field c d) 0) (sub.wrap (d_top (field c d)) (d_base (field c d))) 0))
(defn __cap_soft_perms {:abi :c} [c Cap] u64
  (perms_of (field c d)))
(defn __cap_soft_type {:abi :c} [c Cap] u64
  (if (ne (field c d) 0) (d_otype (field c d)) 0))

(defn __cap_soft_equal {:abi :c} [a Cap, b Cap] u64
  (let [da (the u64 (field a d)), db (the u64 (field b d))]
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

(defn __cap_soft_subset {:abi :c} [a Cap, b Cap] u64
  (let [da (the u64 (field a d)), db (the u64 (field b d))]
    (if (if (eq da 0) true (eq db 0))
      0
      (if (if (ge (d_base db) (d_base da))
            (if (le (d_top db) (d_top da)) (eq (and (perms_of db) (bit_not (perms_of da))) 0) false)
            false)
        1
        0))))

(defn __cap_soft_seal {:abi :c} [c Cap, key Cap] Cap
  (untagged c))

(defn __cap_soft_seal_entry {:abi :c} [c Cap] Cap
  (let [d (the u64 (field c d))]
    (if (if (eq d 0) true (sealed d))
      (untagged c)
      (make Cap {:a (field c a), :d (__cap_soft_desc (d_base d) (d_top d) (perms_of d) 1)}))))

(defn __cap_soft_unseal {:abi :c} [c Cap, key Cap] Cap
  (let [d (the u64 (field c d)), k (the u64 (field key d))]
    (if (if (eq d 0) true (if (not (sealed d)) true (if (eq k 0) true (sealed k))))
      (untagged c)
      (if (if (lt (d_base d) (d_base k)) true
            (if (gt (d_top d) (d_top k)) true (ne (and (perms_of d) (bit_not (perms_of k))) 0)))
        (untagged c)
        (make Cap {:a (field c a), :d (__cap_soft_desc (d_base d) (d_top d) (perms_of d) 0)})))))

(defn __cap_soft_load_filter {:abi :c} [c Cap, auth u64] Cap
  (let [d (the u64 (field c d))]
    (if (eq d 0)
      c
      (let [ap (the u64 (perms_of auth))]
        (if (eq (and ap P_C) 0)
          (untagged c)
          (let [^:mut p (the u64 (perms_of d))]
            (if (if (eq (and ap P_LM) 0) (not (sealed d)) false)
              (set! p (and p (bit_not (or P_W P_LM)))))
            (if (ne p (perms_of d))
              (make Cap {:a (field c a), :d (__cap_soft_desc (d_base d) (d_top d) (legalise p) (d_otype d))})
              c)))))))

(defn __cap_soft_store_filter {:abi :c} [c Cap, auth u64] Cap
  (if (eq (field c d) 0)
    c
    (if (eq (and (perms_of auth) P_C) 0) (untagged c) c)))

(defn __cap_soft_load_filter_at {:abi :c} [at (ptr Cap), auth u64] unit
  (unsafe {:safety "`at` is a capability slot the soft lowering passes, valid for a read and a write"}
    (set! (deref at) (__cap_soft_load_filter (deref at) auth))))

(defn __cap_soft_store_filter_at {:abi :c} [at (ptr Cap), auth u64] unit
  (unsafe {:safety "`at` is a capability slot the soft lowering passes, valid for a read and a write"}
    (set! (deref at) (__cap_soft_store_filter (deref at) auth))))

(defn __cap_soft_root {:abi :c} [base u64, length u64, perms u64, otype u64] u64
  (let [^:mut i (the usize 0), ^:mut found (the u64 0)]
    (while (if (eq found 0) (lt i used) false)
      (let [e (the Desc (index pool i))]
        (if (if (eq (field e base) base)
              (if (eq (field e top) (add.wrap base length))
                (if (eq (field e otype) otype) (eq (and (field e perms) (bit_not SEALED)) perms) false)
                false)
              false)
          (set! found (add.wrap (pool_address) (mul.wrap (cast u64 i) 32)))))
      (set! i (add.wrap i 1)))
    (if (ne found 0) found (__cap_soft_desc base (add.wrap base length) perms otype))))
