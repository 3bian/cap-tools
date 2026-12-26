(ns stdin {:language :c++})
(declare-record Box)
(deftype long-long i64)
(deftype unsigned-long-long u64)
(deftype char u8)
(deftype wchar_t i32)
(deftype char8_t u8)
(deftype char16_t u16)
(deftype char32_t u32)
(loc "<stdin>" 1 1)
(record Box {:repr :c} [value i32])
(loc "<stdin>" 5 1)
(defn cxx/_Z3useSt10unique_ptrI3BoxSt14default_deleteIS0_EE {:cpp/name "use"} [b (own Box)] i32
(loc "<stdin>" 6 5)
(return (field (deref b) value)))
(loc "<stdin>" 9 1)
(defn main [] i32
(loc "<stdin>" 10 5)
(let [^:mut p (the (own Box) (begin
(let [^:mut __cap_new.1 (the (own Box) (cap-alloc Box))]
(move __cap_new.1))))]
(loc "<stdin>" 11 5)
(set! (field (deref p) value) (the i32 7))
(loc "<stdin>" 12 5)
(let [^:mut r (cxx/_Z3useSt10unique_ptrI3BoxSt14default_deleteIS0_EE (move p))]
(loc "<stdin>" 13 5)
(return (add.trap (field (deref p) value) r)))))
