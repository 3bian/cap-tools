;; --target rv64imacy
(ns layout-rvy)
(record holder {:repr :c} [a u8, c (cap u8), n usize])
(record pointers {:repr :c} [a u8, next (ptr pointers), o (own u32)])
(record handles {:repr :c, :regions [r]} [a u32, i uintcap, s (slice u8 :region r)])
(record packed-ints {:repr :c, :packed 1} [a u8, b u64])
