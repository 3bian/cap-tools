(ns stdin {:language :c++})
(declare-record Noisy)
(deftype long-long i64)
(deftype unsigned-long-long u64)
(deftype char u8)
(deftype wchar_t i32)
(deftype char8_t u8)
(deftype char16_t u16)
(deftype char32_t u32)
(loc "<stdin>" 1 1)
(loc "<stdin>" 3 1)
(record Noisy {:repr :c, :destructor cxx/_ZN5NoisyD1Ev} [name_ (ptr char) {:cpp/const [1]}])
(declare cxx/_ZN5NoisyD1Ev [p0 (ptr Noisy) {:counted-by 1}] unit)
(loc "<stdin>" 5 5)
(defn cxx/_ZN5NoisyC1EPKc {:cpp/in-class true} [this (ptr Noisy) {:initializes true, :counted-by 1}, name (ptr char) {:cpp/const [1]}] unit
(set! (field (deref this) name_) name)
(begin))
(loc "<stdin>" 6 6)
(extern c/puts {:abi :c, :zero-terminated [s], :retains :none} [s (ptr char) {:cpp/const [1]}] i32)
(defn cxx/_ZN5NoisyD1Ev {:cpp/in-class true} [this (ptr Noisy) {:counted-by 1}] unit
(begin
(c/puts (field (deref this) name_))))
(defn cxx/_ZN5NoisyC1ERKS_ {:cpp/made "copy"} [this (ptr Noisy) {:initializes true, :counted-by 1}, other (lease read Noisy)] unit
(set! (field (deref this) name_) (field (deref other) name_)))
(defn cxx/_ZN5NoisyaSERKS_ {:cpp/made "copy"} [this (ptr Noisy) {:counted-by 1}, other (lease read Noisy)] (lease write Noisy)
(set! (field (deref this) name_) (field (deref other) name_))
(return (borrow-mut (deref this))))
(loc "<stdin>" 11 1)
(def ^{:static true, :private true, :cpp/const [0]} str.1 (array char 2) (make (array char 2) 97 0))
(def ^{:static true, :private true, :cpp/const [0]} str.2 (array char 2) (make (array char 2) 98 0))
(defn main [] i32
(loc "<stdin>" 12 5)
(let [^:mut a (the Noisy (uninit Noisy))]
(cxx/_ZN5NoisyC1EPKc (addr-of a) (addr-of (index str.1 0)))
(loc "<stdin>" 13 5)
(let [^:mut b (the Noisy (uninit Noisy))]
(cxx/_ZN5NoisyC1EPKc (addr-of b) (addr-of (index str.2 0)))
(loc "<stdin>" 14 5)
(return (the i32 0)))))
