(ns enums {:edition 2024})
(loc "enums.rs" 3 1)
(enum Kind {:derive [:Clone :Copy :PartialEq :Eq], :repr :u8} u8 [Small 1, Large 2])
(loc "enums.rs" 10 1)
(variant Shape [Empty [], Circle [0 u32], Rect [w u32, h u32]])
(declare area [s Shape] u32)
(declare kind [s (lease read Shape)] Kind)
(declare weight [k Kind] u32)
(declare digit [b u8] u32)
(declare circle [r u32] Shape)
(loc "enums.rs" 16 1)
(defn area [s Shape] u32
  (loc "enums.rs" 17 5)
  (switch (tag s)
    (case :Empty
      0)
    (case :Circle
      (let [r (the u32 (field s Circle.0))]
        (mul.trap (mul.trap 3 r) r)))
    (case :Rect
      (let [w (the u32 (field s Rect.w)), h (the u32 (field s Rect.h))]
        (mul.trap w h)))))
(loc "enums.rs" 24 1)
(defn kind [s (lease read Shape)] Kind
  (loc "enums.rs" 25 5)
  (if (if (eq (tag (deref s)) :Rect) (let [w (borrow (field (deref s) Rect.w))] (gt (deref w) 10)) false)
    (let [w (borrow (field (deref s) Rect.w))]
      Kind.Large)
    Kind.Small))
(loc "enums.rs" 31 1)
(defn weight [k Kind] u32
  (loc "enums.rs" 32 5)
  (switch k
    (case Kind.Small
      1)
    (case Kind.Large
      5)
    (default (trap))))
(loc "enums.rs" 38 1)
(defn digit [b u8] u32
  (loc "enums.rs" 39 5)
  (if (if (ge b #u8 48) (le b #u8 57) false)
    (cast u32 (sub.trap b #u8 48))
    (if (if (eq b #u8 97) true (eq b #u8 65))
      10
      0)))
(loc "enums.rs" 46 1)
(defn circle [r u32] Shape
  (loc "enums.rs" 47 5)
  (if (eq r 0)
    (make Shape [:Empty])
    (make Shape [:Circle {:0 r}])))
