;; --target rv32imac
(ns layout-rv32)
(record mixed {:repr :c} [a u8, b u32, c u64, d u16])
(record bits-wide {:repr :c} [a u8, b u64 {:bits 40}, c u64 {:bits 30}])
(record words {:repr :c} [a char8, b usize, c f64, d ptraddr])
(record pointers {:repr :c} [a u8, next (ptr pointers)])
(record packed2 {:repr :c, :packed 2} [a u8, b u64, c u16])
(record wide {:repr :c} [a u8, b i128])
