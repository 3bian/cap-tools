(ns stdin {:language :c++})
(deftype long-long i64)
(deftype unsigned-long-long u64)
(deftype char u8)
(deftype wchar_t i32)
(deftype char8_t u8)
(deftype char16_t u16)
(deftype char32_t u32)
(template max {:kind :function} [(typename T)] (loc "<stdin>" 2 1)
(defn max {:cpp/name "max", :cpp/template "max"} [a T, b T] T (begin
(loc "<stdin>" 3 5)
(return (if (gt a b) a b))))
)
(loc "<stdin>" 6 1)
(declare cxx/_Z3maxIiET_S0_S0_ [p0 i32, p1 i32] i32)
(declare cxx/_Z3maxIlET_S0_S0_ [p0 i64, p1 i64] i64)
(defn main [] i32
(loc "<stdin>" 7 5)
(let [^:mut i ^{:cpp/explicit-args true} (cxx/_Z3maxIiET_S0_S0_ (the i32 1) (the i32 2))]
(loc "<stdin>" 8 5)
(let [^:mut l ^{:cpp/explicit-args true} (cxx/_Z3maxIlET_S0_S0_ (the i64 3) (the i64 4))]
(loc "<stdin>" 9 5)
(let [^:mut j ^{:cpp/explicit-args true} (cxx/_Z3maxIiET_S0_S0_ i (the i32 5))]
(loc "<stdin>" 10 5)
(return (cast i32 (sub.trap (sub.trap l (cast i64 i)) (cast i64 j))))))))
(loc "<stdin>" 2 1)
(defn cxx/_Z3maxIiET_S0_S0_ {:cpp/name "max", :cpp/template true} [a i32, b i32] i32
(loc "<stdin>" 3 5)
(return (if (gt a b) a b)))
(loc "<stdin>" 2 1)
(defn cxx/_Z3maxIlET_S0_S0_ {:cpp/name "max", :cpp/template true} [a i64, b i64] i64
(loc "<stdin>" 3 5)
(return (if (gt a b) a b)))
