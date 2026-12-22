(ns owners)
;; Task 7.7.1: owners released at the end of their scope (draft section 4 rule 8),
;; on every exit, and not again once moved or freed.
(record two [p (own u32), q (own u32)])
(declare take [o (own u32)] unit)

;; The end of a let.
(defn let-end [] u32 (let [o (the (own u32) (cap-alloc u32))] 1))
;; Moved: its slot is emptied, so the release finds nothing.
(defn moved [] unit (let [o (the (own u32) (cap-alloc u32))] (take o)))
;; Freed: emptied the same way.
(defn freed [] unit (let [o (the (own u32) (cap-alloc u32))] (cap-free o)))
;; A return from inside two lets releases both, the inner first.
(defn early [] u32
  (let [a (the (own u32) (cap-alloc u32))]
    (let [b (the (own u32) (cap-alloc u32))] (begin (return 7) 0))))
;; break and continue release what the loop body bound.
(defn looping [n u32] unit
  (let [^:mut i (the u32 0)]
    (loop
      (let [o (the (own u32) (cap-alloc u32))]
        (begin
          (set! i (add.wrap i 1))
          (if (eq i n) (break))
          (continue))))))
;; go out of a let.
(defn jumping [] unit
  (tagbody
    again
    (let [o (the (own u32) (cap-alloc u32))] (go done))
    done))
;; An unused owner parameter is released at the end of the function.
(defn param [o (own u32)] unit unit)
;; Assignment releases what the owner still holds first.
(defn assign [] unit
  (let [^:mut o (the (own u32) (cap-alloc u32))] (set! o (cap-alloc u32))))
;; Owners inside a record: one moved out, the other released.
(defn fields [r two] unit (take (field r p)))
;; An array longer than 4 is walked by a loop.
(defn many [a (array (own u32) 6)] unit unit)
;; A tagged option is released only when some.
(defn tagged [o (option two)] unit unit)
;; An uninitialised owner starts empty.
(defn fresh [] unit (let [o (the (own u32) (uninit (own u32)))] unit))
;; forget leaks; a dropped value is released.
(defn leak [o (own u32)] unit (forget o))
(defn dropped [] u32 (begin (cap-alloc u32) 1))
;; A global owner taken is emptied; assigning releases what it holds.
(def held (own u32) (uninit (own u32)))
(defn global [] unit (begin (take held) (set! held (cap-alloc u32))))
;; Through a write lease: checked (soft), released, then stored.
(defn through [p (lease write (own u32))] unit (set! (deref p) (cap-alloc u32)))
