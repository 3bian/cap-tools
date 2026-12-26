(ns expressions {:edition 2024, :allow [:dead_code :unused_variables :unused_mut :unused_assignments]})
(loc "expressions.rs" 4 1)
(record Pair [a u32, b u32])
(loc "expressions.rs" 9 1)
(variant Token [Word [0 u32, 1 u32], Mark [at u32], End []])
(declare arithmetic [a u32, b u32, s i32] u32)
(declare places [p (lease write Pair), xs (lease write (array u32 4)), t (tuple u32 u64)] u64)
(declare literals [] (tuple u8 char32 bool u64))
(declare control [n u32, o (option u32), r (Result u32 u32)] (Result u32 u32))
(declare patterns [t Token, b u8] u32)
(declare calls [p (lease read Pair)] (option u32))
(declare references [x (lease read (lease read u8)), y (lease read (lease write u8))] u8)
(loc "expressions.rs" 15 1)
(def ^{:private true} BYTES (slice u8) (include_bytes! "even.rs"))
(loc "expressions.rs" 17 1)
(defn arithmetic [a u32, b u32, s i32] u32
  (loc "expressions.rs" 18 5)
  (let [c (sub.trap (add.trap a (mul.trap b 2)) (rem.trap (div.trap a 3) 5))]
    (loc "expressions.rs" 19 5)
    (let [d (or (and (shr.trap (shl.trap a 2) 1) b) (xor a 3))]
      (loc "expressions.rs" 20 5)
      (let [e (sub.trap 0 s)]
        (loc "expressions.rs" 21 5)
        (let [f #i32 -5]
          (loc "expressions.rs" 22 5)
          (let [^:mut g c]
            (loc "expressions.rs" 23 5)
            (set! g (add.trap g 1))
            (loc "expressions.rs" 24 5)
            (set! g (sub.trap g 1))
            (loc "expressions.rs" 25 5)
            (set! g (mul.trap g 2))
            (loc "expressions.rs" 26 5)
            (set! g (div.trap g 2))
            (loc "expressions.rs" 27 5)
            (set! g (rem.trap g 7))
            (loc "expressions.rs" 28 5)
            (set! g (and g 3))
            (loc "expressions.rs" 29 5)
            (set! g (or g 4))
            (loc "expressions.rs" 30 5)
            (set! g (xor g 1))
            (loc "expressions.rs" 31 5)
            (set! g (shl.trap g 1))
            (loc "expressions.rs" 32 5)
            (set! g (shr.trap g 1))
            (loc "expressions.rs" 33 5)
            (let [h (not a)]
              (loc "expressions.rs" 34 5)
              (let [ok (if (if (if (eq a b) true (if (ne a b) (lt a b) false)) true (if (gt a b) (le a b) false)) true (ge a b))]
                (loc "expressions.rs" 35 5)
                (let [k (add.trap (add.trap (cast u32 s) (cast u32 e)) (cast u32 f))]
                  (loc "expressions.rs" 36 5)
                  (if (if ok (not (gt a 0)) false)
                    c
                    (add.trap (add.trap (add.trap d g) h) k)))))))))))
(loc "expressions.rs" 39 1)
(defn places [p (lease write Pair), xs (lease write (array u32 4)), t (tuple u32 u64)] u64
  (loc "expressions.rs" 40 5)
  (set! (field p a) (index xs 0))
  (loc "expressions.rs" 41 5)
  (set! (index xs 1) (field p b))
  (loc "expressions.rs" 42 5)
  (let [r (borrow (field p a))]
    (loc "expressions.rs" 43 5)
    (let [m (borrow-mut (index xs 2))]
      (loc "expressions.rs" 44 5)
      (set! (deref m) (deref r))
      (loc "expressions.rs" 45 5)
      (let [s (borrow (index xs (range 1 3)))]
        (loc "expressions.rs" 46 5)
        (let [all (borrow (index xs (range-full)))]
          (loc "expressions.rs" 47 5)
          (let [tail (borrow (index xs (range-from 2)))]
            (loc "expressions.rs" 48 5)
            (let [head (borrow (index xs (range-to 2)))]
              (loc "expressions.rs" 49 5)
              (let [incl (borrow (index xs (range-inclusive 0 1)))]
                (loc "expressions.rs" 50 5)
                (let [first (field t 0)]
                  (loc "expressions.rs" 51 5)
                  (add.trap (add.trap (field t 1) (cast u64 first)) (cast u64 (.len s))))))))))))
(loc "expressions.rs" 54 1)
(defn literals [] (tuple u8 char32 bool u64)
  (loc "expressions.rs" 55 5)
  (let [bytes_ (byte-array [97 34 98 10])]
    (loc "expressions.rs" 56 5)
    (let [text "tab\there é"]
      (loc "expressions.rs" 57 5)
      (let [byte #u8 39]
        (loc "expressions.rs" 58 5)
        (let [ch \x]
          (loc "expressions.rs" 59 5)
          (let [hex (add.trap (add.trap (add.trap #u64 255 15) 10) 1000)]
            (loc "expressions.rs" 60 5)
            (let [unit unit]
              (loc "expressions.rs" 61 5)
              (let [arr (make (array _ 3) 1 2 3)]
                (loc "expressions.rs" 62 5)
                (let [rep (repeat 16 #u8 0)]
                  (loc "expressions.rs" 63 5)
                  (let [tup (make (tuple _ _) 1 2)]
                    (loc "expressions.rs" 64 5)
                    (let [one (make (tuple _) 1)]
                      (loc "expressions.rs" 65 5)
                      (make (tuple _ _ _ _) (add.trap (add.trap byte (index bytes_ 0)) (index rep 0)) ch false (add.trap hex (cast u64 (.len BYTES)))))))))))))))
(loc "expressions.rs" 68 1)
(defn control [n u32, o (option u32), r (Result u32 u32)] (Result u32 u32)
  (loc "expressions.rs" 69 5)
  (let [v (? r)]
    (loc "expressions.rs" 70 5)
    (let [^:mut i 0]
      (loc "expressions.rs" 71 5)
      (while (lt i n)
        (loc "expressions.rs" 72 9)
        (set! i (add.trap i 1))
        (loc "expressions.rs" 73 9)
        (if (eq i 3) (begin
          (loc "expressions.rs" 74 13)
          (continue)) (if (eq i 5) (begin
          (loc "expressions.rs" 76 13)
          (break)))))
      (loc "expressions.rs" 79 5)
      (let [w (loop
        (loc "expressions.rs" 80 9)
        (break 9))]
        (loc "expressions.rs" 82 5)
        (if (let? (Some x) o) (begin
          (loc "expressions.rs" 83 9)
          (return (Ok x))))
        (loc "expressions.rs" 85 5)
        (let [^:mut q o]
          (loc "expressions.rs" 86 5)
          (while (let? (Some x) q)
            (loc "expressions.rs" 87 9)
            (set! q None))
          (loc "expressions.rs" 89 5)
          (if (if (if (let? (Some x) o) (gt x 2) false) (let? (Ok y) r) false) (begin
            (loc "expressions.rs" 90 9)
            (return (Ok (add.trap x y)))))
          (loc "expressions.rs" 92 5)
          (let [p (make Pair {:a 1, :b v})]
            (loc "expressions.rs" 93 5)
            (let [(Pair {a a, :rest true}) p]
              (loc "expressions.rs" 94 5)
              (if (eq (field p a) (field (make Pair {:a 0, :b 0}) a)) (begin
                (loc "expressions.rs" 95 9)
                (return (Err a))))
              (loc "expressions.rs" 97 5)
              (match o
                [(or (Some 0) None) (Ok w)]
                [(Some (range-inclusive 1 9)) (Ok 1)]
                [(Some x) :if (gt x 100)
                  (Ok x)]
                [(Some _) (Err 0)]))))))))
(loc "expressions.rs" 107 1)
(defn patterns [t Token, b u8] u32
  (loc "expressions.rs" 108 5)
  (let [[x (mut y)] (make (tuple _ _) #u32 1 #u32 2)]
    (loc "expressions.rs" 109 5)
    (set! y (add.trap y x))
    (loc "expressions.rs" 110 5)
    (let [k (match b
      [(range-inclusive #u8 97 #u8 122) 1]
      [(or #u8 48 #u8 49) 2]
      [_ 3])]
      (loc "expressions.rs" 115 5)
      (match t
        [(Token.Word a ..) (add.trap (add.trap a y) k)]
        [(Token.Mark {at position}) position]
        [Token.End 0]))))
(loc "expressions.rs" 122 1)
(defn calls [p (lease read Pair)] (option u32)
  (loc "expressions.rs" 123 5)
  (let [n (? (.checked_add (.max (field p a) (field p b)) 1))]
    (loc "expressions.rs" 124 5)
    (let [raw (addr-of (field p a))]
      (loc "expressions.rs" 125 5)
      (let [v (unsafe {:safety "an unsafe block in the Rust source"}
        (loc "expressions.rs" 125 22)
        (deref raw))]
        (loc "expressions.rs" 126 5)
        (? (.map (match (Some n)
          [(Some m) (Some m)]
          [None None]) Some))))))
(loc "expressions.rs" 133 1)
(defn references [x (lease read (lease read u8)), y (lease read (lease write u8))] u8
  (loc "expressions.rs" 134 5)
  (let [(borrow (borrow a)) x]
    (loc "expressions.rs" 135 5)
    (match y
      [(borrow (borrow-mut b)) (add.trap a b)])))
