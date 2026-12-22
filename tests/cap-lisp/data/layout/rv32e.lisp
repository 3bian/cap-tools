;; --target rv32emc
(ns layout-rv32e)
(record mixed {:repr :c} [a u8, b u32, c u64, d u16])
(record doubles {:repr :c} [a u8, b f64, c i64 {:bits 33}])
