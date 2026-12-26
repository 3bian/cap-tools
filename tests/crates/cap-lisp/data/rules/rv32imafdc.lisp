(ns rows)
;; Task 7.14: one function per selection rule or vector row that fires
;; on --target rv32imafdc, chosen to match the row's pattern and types.
;; The lowerings are goldens; rows.lisp says where each row falls back.
(defn row-f2i-trap-gt-rv32-w-narrow-d [x f64] i8 (cast.trap i8 x))
(defn row-f2i-sat-rv32-w-narrow-d [x f64] i8 (cast i8 x))
(defn row-f2i-trap-gt-rv32-w-xlen-d [x f64] i32 (cast.trap i32 x))
(defn row-f2i-sat-rv32-w-xlen-d [x f64] i32 (cast i32 x))
(defn row-f2i-trap-gt-rv32-wu-narrow-d [x f64] u8 (cast.trap u8 x))
(defn row-f2i-sat-rv32-wu-narrow-d [x f64] u8 (cast u8 x))
(defn row-f2i-trap-gt-rv32-wu-xlen-d [x f64] u32 (cast.trap u32 x))
(defn row-f2i-sat-rv32-wu-xlen-d [x f64] u32 (cast u32 x))
(defn row-i2f-rv32-w-narrow-d [x i8] f64 (cast f64 x))
(defn row-i2f-rv32-w-xlen-d [x i32] f64 (cast f64 x))
(defn row-i2f-rv32-wu-narrow-d [x u8] f64 (cast f64 x))
(defn row-i2f-rv32-wu-xlen-d [x u32] f64 (cast f64 x))
