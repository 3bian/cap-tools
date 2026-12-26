(ns stdin {:language :c++})
(loc "<stdin>" 1 1)
(declare puts {:extern true} [s (ptr (const char))] int)
(loc "<stdin>" 3 1)
(record Part {:destructor cxx/_ZN4PartD1Ev} [name (ptr (const char))])
(declare cxx/_ZN4PartC1EPKc [this (ptr Part) {:initializes true, :counted-by 1}, n (ptr (const char))] void)
(declare cxx/_ZN4PartD1Ev [this (ptr Part) {:counted-by 1}] void)
(declare cxx/_ZN4PartC1ERKS_ {:cpp/made "copy"} [this (ptr Part) {:initializes true, :counted-by 1}, other (lease read Part)] void)
(declare cxx/_ZN4PartaSERKS_ {:cpp/made "copy"} [this (ptr Part) {:counted-by 1}, other (lease read Part)] (lease write Part))
(loc "<stdin>" 4 5)
(defn cxx/_ZN4PartC1EPKc {:cpp/in-class true} [this (ptr Part) {:initializes true, :counted-by 1}, n (ptr (const char))] void (begin
(set! (field (deref this) name) n)
(begin)))
(loc "<stdin>" 5 6)
(defn cxx/_ZN4PartD1Ev {:cpp/in-class true} [this (ptr Part) {:counted-by 1}] void (begin
(begin
(call puts (field (deref this) name)))))
(defn cxx/_ZN4PartC1ERKS_ {:cpp/made "copy"} [this (ptr Part) {:initializes true, :counted-by 1}, other (lease read Part)] void (begin
(set! (field (deref this) name) (field (deref other) name))))
(defn cxx/_ZN4PartaSERKS_ {:cpp/made "copy"} [this (ptr Part) {:counted-by 1}, other (lease read Part)] (lease write Part) (begin
(set! (field (deref this) name) (field (deref other) name))
(return (borrow-mut (deref this)))))
(loc "<stdin>" 9 1)
(record Base {:destructor cxx/_ZN4BaseD1Ev} [value int])
(declare cxx/_ZN4BaseC1Ei [this (ptr Base) {:initializes true, :counted-by 1}, v int] void)
(declare cxx/_ZN4BaseD1Ev [this (ptr Base) {:counted-by 1}] void)
(declare cxx/_ZN4BaseC1ERKS_ {:cpp/made "copy"} [this (ptr Base) {:initializes true, :counted-by 1}, other (lease read Base)] void)
(declare cxx/_ZN4BaseaSERKS_ {:cpp/made "copy"} [this (ptr Base) {:counted-by 1}, other (lease read Base)] (lease write Base))
(loc "<stdin>" 10 5)
(defn cxx/_ZN4BaseC1Ei {:cpp/in-class true} [this (ptr Base) {:initializes true, :counted-by 1}, v int] void (begin
(set! (field (deref this) value) v)
(begin)))
(loc "<stdin>" 11 6)
(defn cxx/_ZN4BaseD1Ev {:cpp/in-class true} [this (ptr Base) {:counted-by 1}] void (begin
(begin
(call puts "base"))))
(defn cxx/_ZN4BaseC1ERKS_ {:cpp/made "copy"} [this (ptr Base) {:initializes true, :counted-by 1}, other (lease read Base)] void (begin
(set! (field (deref this) value) (field (deref other) value))))
(defn cxx/_ZN4BaseaSERKS_ {:cpp/made "copy"} [this (ptr Base) {:counted-by 1}, other (lease read Base)] (lease write Base) (begin
(set! (field (deref this) value) (field (deref other) value))
(return (borrow-mut (deref this)))))
(loc "<stdin>" 15 1)
(record Whole {:base Base, :destructor cxx/_ZN5WholeD1Ev} [__base Base, first Part, second Part])
(declare cxx/_ZN5WholeC1Ev [this (ptr Whole) {:initializes true, :counted-by 1}] void)
(declare cxx/_ZN5WholeD1Ev [this (ptr Whole) {:counted-by 1}] void)
(declare cxx/_ZNK5Whole3getEv [this (ptr (const Whole)) {:counted-by 1}] int)
(declare cxx/_ZNK5Whole5twiceEi [this (ptr (const Whole)) {:counted-by 1}, x int] int)
(declare cxx/_ZN5WholeC1ERKS_ {:cpp/made "copy"} [this (ptr Whole) {:initializes true, :counted-by 1}, other (lease read Whole)] void)
(declare cxx/_ZN5WholeaSERKS_ {:cpp/made "copy"} [this (ptr Whole) {:counted-by 1}, other (lease read Whole)] (lease write Whole))
(loc "<stdin>" 16 5)
(defn cxx/_ZN5WholeC1Ev {:cpp/in-class true} [this (ptr Whole) {:initializes true, :counted-by 1}] void (begin
(call cxx/_ZN4BaseC1Ei (addr-of (field (deref this) __base)) (the int 1))
(call cxx/_ZN4PartC1EPKc (addr-of (field (deref this) first)) "first")
(call cxx/_ZN4PartC1EPKc (addr-of (field (deref this) second)) "second")
(begin)))
(loc "<stdin>" 17 6)
(defn cxx/_ZN5WholeD1Ev {:cpp/in-class true} [this (ptr Whole) {:counted-by 1}] void (begin
(begin
(call puts "whole"))
(call cxx/_ZN4PartD1Ev (addr-of (field (deref this) second)))
(call cxx/_ZN4PartD1Ev (addr-of (field (deref this) first)))
(call cxx/_ZN4BaseD1Ev (addr-of (field (deref this) __base)))))
(loc "<stdin>" 18 9)
(defn cxx/_ZNK5Whole3getEv {:cpp/in-class true} [this (ptr (const Whole)) {:counted-by 1}] int (begin
(return (add (field (field (deref this) __base) value) (call cxx/_ZNK5Whole5twiceEi this (the int 1))))))
(loc "<stdin>" 19 9)
(defn cxx/_ZNK5Whole5twiceEi {:cpp/in-class true} [this (ptr (const Whole)) {:counted-by 1}, x int] int (begin
(return (mul (the int 2) x))))
(defn cxx/_ZN5WholeC1ERKS_ {:cpp/made "copy"} [this (ptr Whole) {:initializes true, :counted-by 1}, other (lease read Whole)] void (begin
(call cxx/_ZN4BaseC1ERKS_ (addr-of (field (deref this) __base)) (borrow (field (deref other) __base)))
(call cxx/_ZN4PartC1ERKS_ (addr-of (field (deref this) first)) (borrow (field (deref other) first)))
(call cxx/_ZN4PartC1ERKS_ (addr-of (field (deref this) second)) (borrow (field (deref other) second)))))
(defn cxx/_ZN5WholeaSERKS_ {:cpp/made "copy"} [this (ptr Whole) {:counted-by 1}, other (lease read Whole)] (lease write Whole) (begin
(call cxx/_ZN4BaseaSERKS_ (addr-of (field (deref this) __base)) (borrow (field (deref other) __base)))
(call cxx/_ZN4PartaSERKS_ (addr-of (field (deref this) first)) (borrow (field (deref other) first)))
(call cxx/_ZN4PartaSERKS_ (addr-of (field (deref this) second)) (borrow (field (deref other) second)))
(return (borrow-mut (deref this)))))
(loc "<stdin>" 24 1)
(defn cxx/_Z4bumpR5Whole {:cpp/name "bump"} [w (lease write Whole)] void (begin
(loc "<stdin>" 25 5)
(set! (field (field (deref w) __base) value) (add (field (field (deref w) __base) value) (the int 1)))))
(loc "<stdin>" 28 1)
(defn main [] int (begin
(loc "<stdin>" 29 5)
(local w Whole)
(call cxx/_ZN5WholeC1Ev (addr-of w))
(loc "<stdin>" 30 5)
(call cxx/_Z4bumpR5Whole (borrow-mut w))
(loc "<stdin>" 31 5)
(begin
(loc "<stdin>" 32 9)
(local inner Part)
(call cxx/_ZN4PartC1EPKc (addr-of inner) "inner"))
(loc "<stdin>" 34 5)
(return (sub (call cxx/_ZNK5Whole3getEv (addr-of w)) (the int 4)))))
