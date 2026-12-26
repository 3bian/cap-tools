(ns rows)
;; Task 7.14: one function per selection rule or vector row that fires
;; on --target rv32imafc, chosen to match the row's pattern and types.
;; The lowerings are goldens; rows.lisp says where each row falls back.
(defn row-f2i-trap-gt-rv32-w-narrow-s [x f32] i8 (cast.trap i8 x))
(defn row-f2i-sat-rv32-w-narrow-s [x f32] i8 (cast i8 x))
(defn row-f2i-trap-rv32-w-xlen-s [x f32] i32 (cast.trap i32 x))
(defn row-f2i-sat-rv32-w-xlen-s [x f32] i32 (cast i32 x))
(defn row-f2i-trap-gt-rv32-wu-narrow-s [x f32] u8 (cast.trap u8 x))
(defn row-f2i-sat-rv32-wu-narrow-s [x f32] u8 (cast u8 x))
(defn row-f2i-trap-rv32-wu-xlen-s [x f32] char32 (cast.trap char32 x))
(defn row-f2i-trap-gt-rv32-wu-xlen-s [x f32] u32 (cast.trap u32 x))
(defn row-f2i-sat-rv32-wu-xlen-s [x f32] u32 (cast u32 x))
(defn row-i2f-rv32-w-narrow-s [x i8] f32 (cast f32 x))
(defn row-i2f-rv32-w-xlen-s [x i32] f32 (cast f32 x))
(defn row-i2f-rv32-wu-narrow-s [x u8] f32 (cast f32 x))
(defn row-i2f-rv32-wu-xlen-s [x u32] f32 (cast f32 x))
