(ns stdin {:language :c++})
(loc "<stdin>" 1 1)
(declare puts {:extern true} [s (ptr (const char))] int)
(loc "<stdin>" 3 1)
(record Noisy {:destructor cxx/_ZN5NoisyD1Ev} [name_ (ptr (const char))])
(declare cxx/_ZN5NoisyC1EPKc [this (ptr Noisy) {:initializes true, :counted-by 1}, name (ptr (const char))] void)
(declare cxx/_ZN5NoisyD1Ev [this (ptr Noisy) {:counted-by 1}] void)
(declare cxx/_ZN5NoisyC1ERKS_ {:cpp/made "copy"} [this (ptr Noisy) {:initializes true, :counted-by 1}, other (lease read Noisy)] void)
(declare cxx/_ZN5NoisyaSERKS_ {:cpp/made "copy"} [this (ptr Noisy) {:counted-by 1}, other (lease read Noisy)] (lease write Noisy))
(loc "<stdin>" 5 5)
(defn cxx/_ZN5NoisyC1EPKc {:cpp/in-class true} [this (ptr Noisy) {:initializes true, :counted-by 1}, name (ptr (const char))] void (begin
(set! (field (deref this) name_) name)
(begin)))
(loc "<stdin>" 6 6)
(defn cxx/_ZN5NoisyD1Ev {:cpp/in-class true} [this (ptr Noisy) {:counted-by 1}] void (begin
(begin
(call puts (field (deref this) name_)))))
(defn cxx/_ZN5NoisyC1ERKS_ {:cpp/made "copy"} [this (ptr Noisy) {:initializes true, :counted-by 1}, other (lease read Noisy)] void (begin
(set! (field (deref this) name_) (field (deref other) name_))))
(defn cxx/_ZN5NoisyaSERKS_ {:cpp/made "copy"} [this (ptr Noisy) {:counted-by 1}, other (lease read Noisy)] (lease write Noisy) (begin
(set! (field (deref this) name_) (field (deref other) name_))
(return (borrow-mut (deref this)))))
(loc "<stdin>" 11 1)
(defn main [] int (begin
(loc "<stdin>" 12 5)
(local a Noisy)
(call cxx/_ZN5NoisyC1EPKc (addr-of a) "a")
(loc "<stdin>" 13 5)
(local b Noisy)
(call cxx/_ZN5NoisyC1EPKc (addr-of b) "b")
(loc "<stdin>" 14 5)
(return (the int 0))))
