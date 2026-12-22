(ns scenarios)
;; Task 7.7: one function per capability-model scenario that lowers; each
;; flavour's lowering is kept as a golden and checked by hand.
(record node [next (cap node), value u32])

;; Widening bounds: the hardware (or the soft helper) clears the tag, and
;; the load through the result traps T02.
(defn widen [c (cap u8), n usize] u8 (deref (cap-narrow c n)))

;; Soft bounds check: the array's own check, and on soft the descriptor's.
(defn pick [r (lease read (array u32 4)), k usize] u32 (index (deref r) k))

;; cap-restrict keeping only `load`: RVY's ypermc takes the clear-set.
(defn keep-load [c (cap u8)] (cap u8) (cap-restrict c (load)))

;; Large stack array: padded to a representable length, bounds exact.
(declare fill [a (ptr (array u8 1000001))] unit)
(defn big [] unit
  (let [^:mut a (the (array u8 1000001) (uninit (array u8 1000001)))]
    (unsafe {:safety "filled by fill"} (fill (addr-of a)))))

;; Copying a record holding capabilities: a capability at a time.
(defn copy-nodes [d (lease write (array node 2)), s (lease read (array node 2))] unit
  (copy-caps d s))

;; Same address, different bounds: eq compares addresses only.
(defn same? [a (cap u8), b (cap u8)] bool (eq a b))
(defn exact? [a (cap u8), b (cap u8)] bool (cap-equal-exact a b))

;; A function's address: sealed as an entry on RVY.
(defn target [] unit unit)
(defn pointer [] (fn [] unit) target)
