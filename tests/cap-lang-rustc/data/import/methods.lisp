(ns methods {:edition 2024})
(loc "methods.rs" 4 1)
(record Counter [count_ u32 {:private true}])
(loc "methods.rs" 9 5)
(def ^:const Counter.START u32 0)
(declare Counter.new [] Counter)
(declare Counter.get [self (lease read Counter)] u32)
(declare Counter.bump [self (lease write Counter), by u32] unit)
(declare Counter.into_count [self Counter] u32)
(declare twice [] u32)
(loc "methods.rs" 11 5)
(defn Counter.new [] Counter
  (loc "methods.rs" 12 9)
  (make Counter {:count_ Counter.START}))
(loc "methods.rs" 15 5)
(defn Counter.get [self (lease read Counter)] u32
  (loc "methods.rs" 16 9)
  (field self count_))
(loc "methods.rs" 19 5)
(defn Counter.bump [self (lease write Counter), by u32] unit
  (loc "methods.rs" 20 9)
  (set! (field self count_) (add.trap (field self count_) by)))
(loc "methods.rs" 23 5)
(defn Counter.into_count [self Counter] u32
  (loc "methods.rs" 24 9)
  (field self count_))
(loc "methods.rs" 28 1)
(defn twice [] u32
  (loc "methods.rs" 29 5)
  (let [^:mut c (the Counter (Counter.new))]
    (loc "methods.rs" 30 5)
    (Counter.bump (borrow-mut c) 1)
    (loc "methods.rs" 31 5)
    (Counter.bump (borrow-mut c) 2)
    (loc "methods.rs" 32 5)
    (let [n (the u32 (Counter.get (borrow c)))]
      (loc "methods.rs" 33 5)
      (add.trap n (Counter.into_count c)))))
