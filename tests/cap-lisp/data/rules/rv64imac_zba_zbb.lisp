(ns rows)
;; Task 7.14: one function per selection rule or vector row that fires
;; on --target rv64imac_zba_zbb, chosen to match the row's pattern and types.
;; The lowerings are goldens; rows.lisp says where each row falls back.
(defn row-and-not-zbb [x i8, y i8] i8 (and x (not y)))
(defn row-or-not-zbb [x i8, y i8] i8 (or x (not y)))
