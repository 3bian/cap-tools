(ns unsafety {:edition 2024})
(loc "unsafety.rs" 4 1)
(record Header {:repr :c} [magic u32, size u16])
(loc "unsafety.rs" 10 1)
(def ^:const LIMIT usize 8)
(declare size {:unsafe true} [p (ptr Header)] u16)
(declare add [n u64] u64)
(declare magic [i usize] u8)
(loc "unsafety.rs" 12 1)
(def ^{:mut true, :private true} TOTAL u64 0)
(loc "unsafety.rs" 14 1)
(def ^{:private true} MAGIC (array u8 3) (include-bytes "bytes.bin"))
(loc "unsafety.rs" 18 1)
(defn size {:unsafe true} [p (ptr Header)] u16
  (loc "unsafety.rs" 19 5)
  (unsafe {:safety "an unsafe block in the Rust source"}
    (loc "unsafety.rs" 19 14)
    (field (deref p) size)))
(loc "unsafety.rs" 22 1)
(defn add [n u64] u64
  (loc "unsafety.rs" 23 5)
  (unsafe {:safety "an unsafe block in the Rust source"}
    (loc "unsafety.rs" 24 9)
    (set! TOTAL (add.trap TOTAL n))
    (loc "unsafety.rs" 25 9)
    TOTAL))
(loc "unsafety.rs" 29 1)
(defn magic [i usize] u8
  (loc "unsafety.rs" 30 5)
  (let [h (the Header (make Header {:magic 7, :size 2}))]
    (loc "unsafety.rs" 31 5)
    (let [p (the (ptr Header) (cast (ptr Header) (borrow h)))]
      (loc "unsafety.rs" 32 5)
      (let [s (the u16 (unsafe {:safety "an unsafe block in the Rust source"}
          (loc "unsafety.rs" 32 22)
          (size p)))]
        (loc "unsafety.rs" 33 5)
        (add.trap (index (borrow MAGIC) (rem.trap (rem.trap i LIMIT) 3)) (cast u8 s))))))
