(ns scenarios)
;; Task 7.13.2: constructor forms, lowered. Run results are checked under
;; qemu by the extended gate.
(record point [x u32, y u32])
(record padded [a u8, b u32, c u16])
(defn a-record [v u32] point (make point {:y v, :x (the u32 1)}))
(defn a-padded [v u32] padded (make padded {:c (cast u16 v), :a (the u8 1), :b v}))
(defn an-array [v u32] (array u32 3) (make (array u32 3) v v (the u32 2)))
(defn a-tuple [v u32] (tuple u32 bool) (make (tuple u32 bool) v true))
(defn some-u32 [v u32] (option u32) (make (option u32) v))
(defn none-u32 [] (option u32) (make (option u32)))
(defn opened [o (option u32)] u32 (if-some [x o] (add.wrap x (the u32 1)) (the u32 0)))
(defn tested [o (option u32)] bool (some? o))
(defn some-owner [] u32
  (let [o (make (option (own u32)) (cap-alloc u32))]
    (if-some [p (move o)] (deref p) (the u32 6))))
(defn zero-filled [v u8] padded (make padded {:c (the u16 3)}))
(defn a-big-zero [] (array u32 40) (make (array u32 40)))
(defn an-element [t (tuple u32 bool)] u32 (field t 0))
