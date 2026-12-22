(ns stdin {:language :c++})
(declare-record Shape)
(declare-record Square)
(declare-record vtable-object.Shape)
(declare-record vtable-object.Square)
(declare-record vtable.Shape)
(declare-record vtable.Square)
(deftype long-long i64)
(deftype unsigned-long-long u64)
(deftype char u8)
(deftype wchar_t i32)
(deftype char8_t u8)
(deftype char16_t u16)
(deftype char32_t u32)
(loc "<stdin>" 1 1)
(loc "<stdin>" 3 1)
(rtti-info cxx/_ZTI5Shape {:type Shape, :name "Shape"})
(record vtable.Shape {:repr :c} [__destructor (fn [(ptr Shape)] unit), __deleting (fn [(ptr Shape)] unit), sides (fn [(ptr Shape)] i32) {:cpp/fn-const [[1]]}, name (fn [(ptr Shape)] (ptr char)) {:cpp/fn-const [[1]], :cpp/result-const [1]}])
(record vtable-object.Shape {:repr :c} [__offset_to_top (ptr u8), __rtti (ptr u8), __slots vtable.Shape])
(record Shape {:repr :c, :destructor cxx/_ZN5ShapeD1Ev} [__vptr (ptr vtable.Shape)])
(declare cxx/_ZN5ShapeD1Ev [p0 (ptr Shape) {:counted-by 1}] unit)
(declare cxx/_ZN5ShapeD0Ev [p0 (ptr Shape) {:counted-by 1}] unit)
(declare cxx/_ZNK5Shape5sidesEv [p0 (ptr Shape) {:counted-by 1}] i32)
(def ^:const cxx/_ZTV5Shape vtable-object.Shape (make vtable-object.Shape {:__offset_to_top nil, :__rtti nil, :__slots (make vtable.Shape {:__destructor cxx/_ZN5ShapeD1Ev, :__deleting cxx/_ZN5ShapeD0Ev, :sides cxx/_ZNK5Shape5sidesEv, :name nil})}))
(loc "<stdin>" 5 14)
(defn cxx/_ZN5ShapeD1Ev {:cpp/in-class true} [this (ptr Shape) {:counted-by 1}] unit
(set! (field (deref this) __vptr) (addr-of (field cxx/_ZTV5Shape __slots)))
(begin))
(loc "<stdin>" 6 17)
(defn cxx/_ZNK5Shape5sidesEv {:cpp/in-class true} [this (ptr Shape) {:counted-by 1}] i32
(return (the i32 0)))
(defn cxx/_ZN5ShapeC1Ev [this (ptr Shape) {:initializes true, :counted-by 1}] unit
(set! (field (deref this) __vptr) (addr-of (field cxx/_ZTV5Shape __slots))))
(defn cxx/_ZN5ShapeC1ERKS_ {:cpp/made "copy"} [this (ptr Shape) {:initializes true, :counted-by 1}, other (lease read Shape)] unit
(set! (field (deref this) __vptr) (addr-of (field cxx/_ZTV5Shape __slots))))
(defn cxx/_ZN5ShapeaSERKS_ {:cpp/made "copy"} [this (ptr Shape) {:counted-by 1}, other (lease read Shape)] (lease write Shape)
(return (borrow-mut (deref this))))
(extern cxx/_ZdlPv {:abi :c, :releases :cxx-new, :nullable [p], :frees [p]} [p (ptr u8)] unit)
(defn cxx/_ZN5ShapeD0Ev [this (ptr Shape) {:counted-by 1}] unit
(cxx/_ZN5ShapeD1Ev this)
(cxx/_ZdlPv (cast (ptr u8) this)))
(loc "<stdin>" 10 1)
(rtti-info cxx/_ZTI6Square {:type Square, :name "Square", :bases [Shape]})
(record vtable.Square {:repr :c} [__destructor (fn [(ptr Shape)] unit), __deleting (fn [(ptr Shape)] unit), sides (fn [(ptr Shape)] i32) {:cpp/fn-const [[1]]}, name (fn [(ptr Shape)] (ptr char)) {:cpp/fn-const [[1]], :cpp/result-const [1]}])
(record vtable-object.Square {:repr :c} [__offset_to_top (ptr u8), __rtti (ptr u8), __slots vtable.Square])
(record Square {:repr :c, :base Shape, :destructor cxx/_ZN6SquareD1Ev} [__base Shape])
(declare cxx/_ZN6SquareD1Ev [p0 (ptr Square) {:counted-by 1}] unit)
(declare cxx/_ZN6SquareD0Ev [p0 (ptr Square) {:counted-by 1}] unit)
(declare cxx/_ZNK6Square5sidesEv [p0 (ptr Square) {:counted-by 1}] i32)
(declare cxx/_ZNK6Square4nameEv [p0 (ptr Square) {:counted-by 1}] (ptr char))
(def ^:const cxx/_ZTV6Square vtable-object.Square (make vtable-object.Square {:__offset_to_top nil, :__rtti nil, :__slots (make vtable.Square {:__destructor (cast (fn [(ptr Shape)] unit) cxx/_ZN6SquareD1Ev), :__deleting (cast (fn [(ptr Shape)] unit) cxx/_ZN6SquareD0Ev), :sides (cast (fn [(ptr Shape)] i32) cxx/_ZNK6Square5sidesEv), :name (cast (fn [(ptr Shape)] (ptr char)) cxx/_ZNK6Square4nameEv)})}))
(loc "<stdin>" 12 9)
(defn cxx/_ZNK6Square5sidesEv {:cpp/in-class true} [this (ptr Square) {:counted-by 1}] i32
(return (the i32 4)))
(loc "<stdin>" 13 17)
(def ^{:static true, :private true, :cpp/const [0]} str.1 (array char 7) (make (array char 7) 115 113 117 97 114 101 0))
(defn cxx/_ZNK6Square4nameEv {:cpp/in-class true, :cpp/result-const [1]} [this (ptr Square) {:counted-by 1}] (ptr char)
(return (addr-of (index str.1 0))))
(defn cxx/_ZN6SquareC1Ev [this (ptr Square) {:initializes true, :counted-by 1}] unit
(cxx/_ZN5ShapeC1Ev (addr-of (field (deref this) __base)))
(set! (field (field (deref this) __base) __vptr) (cast (ptr vtable.Shape) (addr-of (field cxx/_ZTV6Square __slots)))))
(defn cxx/_ZN6SquareD1Ev [this (ptr Square) {:counted-by 1}] unit
(cxx/_ZN5ShapeD1Ev (addr-of (field (deref this) __base))))
(defn cxx/_ZN6SquareC1ERKS_ {:cpp/made "copy"} [this (ptr Square) {:initializes true, :counted-by 1}, other (lease read Square)] unit
(cxx/_ZN5ShapeC1ERKS_ (addr-of (field (deref this) __base)) (borrow (field (deref other) __base)))
(set! (field (field (deref this) __base) __vptr) (cast (ptr vtable.Shape) (addr-of (field cxx/_ZTV6Square __slots)))))
(defn cxx/_ZN6SquareaSERKS_ {:cpp/made "copy"} [this (ptr Square) {:counted-by 1}, other (lease read Square)] (lease write Square)
(cxx/_ZN5ShapeaSERKS_ (addr-of (field (deref this) __base)) (borrow (field (deref other) __base)))
(return (borrow-mut (deref this))))
(defn cxx/_ZN6SquareD0Ev [this (ptr Square) {:counted-by 1}] unit
(cxx/_ZN6SquareD1Ev this)
(cxx/_ZdlPv (cast (ptr u8) this)))
(loc "<stdin>" 16 1)
(defn cxx/_Z5countRK5Shape {:cpp/name "count"} [s (lease read Shape)] i32
(loc "<stdin>" 17 5)
(return (begin
(let [^{:mut true, :cpp/const [1]} __cap_this.1 (the (ptr Shape) (addr-of (deref s)))]
((field (deref (field (deref __cap_this.1) __vptr)) sides) __cap_this.1)))))
(loc "<stdin>" 20 1)
(extern cxx/_Znwm {:abi :c, :allocates true, :acquires :cxx-new, :destructor cxx/_ZdlPv, :returns :owned, :result-size (bytes n)} [n u64] (ptr u8))
(extern c/puts {:abi :c, :zero-terminated [s], :retains :none} [s (ptr char) {:cpp/const [1]}] i32)
(defn main [] i32
(loc "<stdin>" 21 5)
(let [^:mut p (the (ptr Shape) (addr-of (field (deref (begin
(let [^:mut __cap_new.2 (the (ptr Square) (cast (ptr Square) (cxx/_Znwm (cast u64 (sizeof Square)))))]
(cxx/_ZN6SquareC1Ev __cap_new.2)
__cap_new.2))) __base)))]
(loc "<stdin>" 22 5)
(c/puts ((field (deref (field (deref p) __vptr)) name) p))
(loc "<stdin>" 23 5)
(let [^:mut n (cxx/_Z5countRK5Shape (borrow (deref p)))]
(loc "<stdin>" 24 5)
(begin
(let [^:mut __cap_delete.3 (the (ptr Shape) p)]
((field (deref (field (deref __cap_delete.3) __vptr)) __deleting) __cap_delete.3)))
(loc "<stdin>" 25 5)
(return (if (eq n (the i32 4)) (the i32 0) (the i32 1))))))
