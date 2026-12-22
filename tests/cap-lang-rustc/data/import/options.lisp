(ns options {:edition 2024})
(declare sum [xs (slice u32)] u32)
(declare find [xs (slice u32), x u32] (option usize))
(declare half [x u32] (result u32 u32))
(declare quarter [x u32] (result u32 u32))
(declare after [xs (slice u32), x u32] (option u32))
(declare drain [o (option u32)] u32)
(loc "options.rs" 3 1)
(defn sum [xs (slice u32)] u32
  (loc "options.rs" 4 5)
  (let [^:mut total (the u32 0)]
    (loc "options.rs" 5 5)
    (let [^:mut i (the usize 0)]
      (loc "options.rs" 6 5)
      (while (lt i (count xs))
        (loc "options.rs" 7 9)
        (set! total (add.trap total (index xs i)))
        (loc "options.rs" 8 9)
        (set! i (add.trap i 1)))
      (loc "options.rs" 10 5)
      total)))
(loc "options.rs" 13 1)
(defn find [xs (slice u32), x u32] (option usize)
  (loc "options.rs" 14 5)
  (let [^:mut i (the usize 0)]
    (loc "options.rs" 15 5)
    (while (lt i (count xs))
      (loc "options.rs" 16 9)
      (if (eq (index xs i) x)
        (begin
        (loc "options.rs" 17 13)
        (return (make (option usize) i))))
      (loc "options.rs" 19 9)
      (set! i (add.trap i 1)))
    (loc "options.rs" 21 5)
    (make (option usize))))
(loc "options.rs" 24 1)
(defn half [x u32] (result u32 u32)
  (loc "options.rs" 25 5)
  (if (eq (rem.trap x 2) 0)
    (make (result u32 u32) [:ok (div.trap x 2)])
    (make (result u32 u32) [:err x])))
(loc "options.rs" 28 1)
(defn quarter [x u32] (result u32 u32)
  (loc "options.rs" 29 5)
  (let [h (the u32 (? (half x)))]
    (loc "options.rs" 30 5)
    (half h)))
(declare rust/slice.u32.first [self (slice u32)] (option (lease read u32)))
(loc "options.rs" 33 1)
(defn after [xs (slice u32), x u32] (option u32)
  (loc "options.rs" 34 5)
  (let [i (the usize (if-some [_v1 (find xs x)] _v1 (return (make (option u32)))))]
    (loc "options.rs" 35 5)
    (let [_m2 (the (option usize) (find xs (add.trap x 1)))]
      (if-some [n _m2]
        (if (gt n i)
          (begin
          (loc "options.rs" 36 9)
          (return (make (option u32) (index xs n)))))))
    (loc "options.rs" 38 5)
    (let [tail (the (slice u32) (subslice xs i))]
      (loc "options.rs" 39 5)
      (let [_m3 (the (option (lease read u32)) (rust/slice.u32.first tail))]
        (if (some? _m3)
          (let [v (the (lease read u32) (if-some [_v5 _m3] _v5 (unreachable)))]
            (make (option u32) (deref v)))
          (if (not (some? _m3))
            (make (option u32))
            (unreachable)))))))
(loc "options.rs" 45 1)
(defn drain [o (option u32)] u32
  (let [^:mut o (the (option u32) o)]
    (loc "options.rs" 46 5)
    (let [^:mut n (the u32 0)]
      (loc "options.rs" 47 5)
      (loop
        (if (some? o)
          (let [v (the u32 (if-some [_v2 o] _v2 (unreachable)))]
            (begin
              (loc "options.rs" 48 9)
              (set! n (add.trap n v))
              (loc "options.rs" 49 9)
              (set! o (if (gt v 0) (make (option u32) (sub.trap v 1)) (make (option u32))))))
          (break)))
      (loc "options.rs" 51 5)
      n)))
