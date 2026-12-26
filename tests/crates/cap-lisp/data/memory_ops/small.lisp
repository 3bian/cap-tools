(ns small)
;; 1- and 2-byte atoms (task 7.14.1): their read-modify-writes are masked
;; lr/sc loops on the aligned word, so not on CHERI hardware (F004).
(def byte (atom u8) 0)
(defn a-load-8 [] u8 (deref byte))
(defn a-store-8 [v u8] u8 (reset! byte v))
(defn a-cas-8 [e u8, n u8] bool (compare-and-set! byte e n))
(defn a-cas-i16 [p (ptr (atom i16)), e i16, n i16] bool (compare-and-set! p e n))
(defn a-swap-8 [v u8] u8 (reset-vals! byte v))
(defn a-bump-16 [p (ptr (atom u16)), n u16] u16 (swap! p add.wrap n))
