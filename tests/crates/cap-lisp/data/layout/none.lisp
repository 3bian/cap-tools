;; --target rv64imac
(ns layout-none)
(record holder {:repr :c} [a u8, c (cap u8), n usize])
(record pointers {:repr :c} [a u8, next (ptr pointers), o (own u32)])
(record lent {:repr :c, :regions [r]} [a u8, r (lease read u32 :region r), b u16])
(record options {:repr :c} [a (option u16), b (option (own u8))])
(record viewed {:repr :c, :regions [r]} [a u8, s (slice u8 :region r)])
