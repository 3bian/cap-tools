;; --target rv32emc_xcheriot
(ns layout-cheriot)
(record holder {:repr :c} [a u8, c (cap u8), n usize])
(record pointers {:repr :c, :regions [r]} [a u8, next (ptr pointers), l (lease read u32 :region r)])
(record mixed {:repr :c} [a u8, b u64, c (cap u8)])
