(ns edition-2021 {:edition 2021, :allow [:dead_code :non_upper_case_globals]})
(loc "edition-2021.rs" 5 5)
(extern labs {:abi :c} [input i64] i64)
(declare magnitude {:unsafe true} [x i64] i64)
(loc "edition-2021.rs" 8 1)
(def ^{:no_mangle true} gen u8 0)
(loc "edition-2021.rs" 11 1)
(defn magnitude {:unsafe true} [x i64] i64
  (unsafe {:safety "the body of an unsafe fn (edition 2021)"}
    (loc "edition-2021.rs" 12 5)
    (labs x)))
