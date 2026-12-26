(ns rows)
;; Task 7.14: one function per selection rule or vector row that fires
;; on --target rv64imacy, chosen to match the row's pattern and types.
;; The lowerings are goldens; rows.lisp says where each row falls back.
(defn row-load-capability-rvy [p (cap (cap u8))] (cap u8) (deref p))
(defn row-store-capability-rvy [p (cap (cap u8)), v (cap u8)] unit (set! (deref p) v))
