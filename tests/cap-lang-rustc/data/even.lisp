(ns even {:edition 2024})
(declare is_even [n u32] bool)
(declare is_odd [n u32] bool)
(loc "even.rs" 4 1)
(defn is_even [n u32] bool
  (loc "even.rs" 5 5)
  (if (eq n 0)
    true
    (is_odd (sub.trap n 1))))
(loc "even.rs" 8 1)
(defn is_odd [n u32] bool
  (loc "even.rs" 9 5)
  (if (eq n 0)
    false
    (is_even (sub.trap n 1))))
