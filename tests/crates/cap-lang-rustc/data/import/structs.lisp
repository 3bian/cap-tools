(ns structs {:edition 2024})
(loc "structs.rs" 3 1)
(record Point [x i32, y i32])
(loc "structs.rs" 8 1)
(record Meters [0 u32])
(loc "structs.rs" 10 1)
(record Marker [])
(declare shifted [p Point, by i32] Point)
(declare origin_sum [] i32)
(loc "structs.rs" 12 1)
(defn shifted [p Point, by i32] Point
  (loc "structs.rs" 13 5)
  (let [q (the Point (make Point {:x (add.trap (field p x) by), :y (field p y)}))]
    (loc "structs.rs" 14 5)
    (let [m (the Meters (make Meters {:0 3}))]
      (loc "structs.rs" 15 5)
      (let [_ (the Marker (make Marker {}))]
        (loc "structs.rs" 16 5)
        (let [^:mut r (the Point q)]
          (loc "structs.rs" 17 5)
          (set! (field r y) (add.trap (field r y) (cast i32 (field m 0))))
          (loc "structs.rs" 18 5)
          r)))))
(loc "structs.rs" 21 1)
(defn origin_sum [] i32
  (loc "structs.rs" 22 5)
  (let [p (the Point (make Point {:x 0, :y 0}))]
    (loc "structs.rs" 23 5)
    (let [_p1 (the Point p), x (the i32 (field _p1 x)), y (the i32 (field _p1 y))]
      (loc "structs.rs" 24 5)
      (add.trap x y))))
