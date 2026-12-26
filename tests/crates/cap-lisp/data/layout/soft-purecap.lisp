;; --target rv32imac-softcaps
(ns layout-soft-purecap)
(record holder {:repr :c} [a u8, c (cap u8), n usize])
(record pointers {:repr :c} [a u8, next (ptr pointers), o (own u32)])
(variant shape [circle [r f32], rect [w u32, h u32], none []])
(record options {:repr :c} [a (option u16), b (option (own u8))])
(deftype byte u8)
(record aliased {:repr :c} [a byte, b (tuple u8 u32)])
