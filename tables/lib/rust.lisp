;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(ns rust)

(defn i32.checked_add [self i32, rhs i32] (option i32)
  (let [sum (the i32 (add.wrap self rhs))]
    (if (lt (and (xor self sum) (xor rhs sum)) 0) (make (option i32)) (make (option i32) sum))))

(defn i64.checked_add [self i64, rhs i64] (option i64)
  (let [sum (the i64 (add.wrap self rhs))]
    (if (lt (and (xor self sum) (xor rhs sum)) 0) (make (option i64)) (make (option i64) sum))))

(defn i128.checked_add [self i128, rhs i128] (option i128)
  (let [sum (the i128 (add.wrap self rhs))]
    (if (lt (and (xor self sum) (xor rhs sum)) 0) (make (option i128))
      (make (option i128) sum))))

(defn u32.checked_add [self u32, rhs u32] (option u32)
  (let [sum (the u32 (add.wrap self rhs))]
    (if (lt sum self) (make (option u32)) (make (option u32) sum))))

(defn u32.checked_sub [self u32, rhs u32] (option u32)
  (if (lt self rhs) (make (option u32)) (make (option u32) (sub.wrap self rhs))))

(defn u64.checked_add [self u64, rhs u64] (option u64)
  (let [sum (the u64 (add.wrap self rhs))]
    (if (lt sum self) (make (option u64)) (make (option u64) sum))))

(defn u128.checked_add [self u128, rhs u128] (option u128)
  (let [sum (the u128 (add.wrap self rhs))]
    (if (lt sum self) (make (option u128)) (make (option u128) sum))))

(defn i64.checked_neg [self i64] (option i64)
  (if (eq self #i64 -9223372036854775808N) (make (option i64))
    (make (option i64) (sub.trap 0 self))))

(defn i128.checked_neg [self i128] (option i128)
  (if (eq self #i128 -170141183460469231731687303715884105728N) (make (option i128))
    (make (option i128) (sub.trap 0 self))))

(defn i64.checked_mul [self i64, rhs i64] (option i64)
  (if (eq self 0) (make (option i64) 0)
    (if (eq self -1) (i64.checked_neg rhs)
      (let [p (the i64 (mul.wrap self rhs))]
        (if (eq (div.trap p self) rhs) (make (option i64) p) (make (option i64)))))))

(defn i128.checked_mul [self i128, rhs i128] (option i128)
  (if (eq self 0) (make (option i128) 0)
    (if (eq self -1) (i128.checked_neg rhs)
      (let [p (the i128 (mul.wrap self rhs))]
        (if (eq (div.trap p self) rhs) (make (option i128) p) (make (option i128)))))))

(defn u32.checked_mul [self u32, rhs u32] (option u32)
  (if (eq self 0) (make (option u32) 0)
    (let [p (the u32 (mul.wrap self rhs))]
      (if (eq (div.trap p self) rhs) (make (option u32) p) (make (option u32))))))

(defn u64.checked_mul [self u64, rhs u64] (option u64)
  (if (eq self 0) (make (option u64) 0)
    (let [p (the u64 (mul.wrap self rhs))]
      (if (eq (div.trap p self) rhs) (make (option u64) p) (make (option u64))))))

(defn u128.checked_mul [self u128, rhs u128] (option u128)
  (if (eq self 0) (make (option u128) 0)
    (let [p (the u128 (mul.wrap self rhs))]
      (if (eq (div.trap p self) rhs) (make (option u128) p) (make (option u128))))))

(defn i128.checked_shl [self i128, rhs u32] (option i128)
  (if (ge rhs 128) (make (option i128)) (make (option i128) (shl.mask self rhs))))

(defn u64.checked_div [self u64, rhs u64] (option u64)
  (if (eq rhs 0) (make (option u64)) (make (option u64) (div.trap self rhs))))

(defn u128.checked_div [self u128, rhs u128] (option u128)
  (if (eq rhs 0) (make (option u128)) (make (option u128) (div.trap self rhs))))

(defn i128.checked_div [self i128, rhs i128] (option i128)
  (if
    (if (eq rhs 0) true
      (if (eq self #i128 -170141183460469231731687303715884105728N) (eq rhs -1) false))
    (make (option i128))
    (make (option i128) (div.trap self rhs))))

(defn u64.checked_rem [self u64, rhs u64] (option u64)
  (if (eq rhs 0) (make (option u64)) (make (option u64) (rem.trap self rhs))))

(defn u128.checked_rem [self u128, rhs u128] (option u128)
  (if (eq rhs 0) (make (option u128)) (make (option u128) (rem.trap self rhs))))

(defn i128.checked_rem [self i128, rhs i128] (option i128)
  (if
    (if (eq rhs 0) true
      (if (eq self #i128 -170141183460469231731687303715884105728N) (eq rhs -1) false))
    (make (option i128))
    (make (option i128) (rem.trap self rhs))))

(defn i32.to_le_bytes [self i32] (array u8 4)
  (let
    [^:mut out (the (array u8 4) (make (array u8 4))), ^:mut v (the u32 (cast u32 self)),
      ^:mut i (the usize 0)]
    (while (lt i 4)
      (set! (index out i) (cast u8 v))
      (set! v (shr.trap v 8))
      (set! i (add.trap i 1)))
    out))

(defn i64.to_le_bytes [self i64] (array u8 8)
  (let
    [^:mut out (the (array u8 8) (make (array u8 8))), ^:mut v (the u64 (cast u64 self)),
      ^:mut i (the usize 0)]
    (while (lt i 8)
      (set! (index out i) (cast u8 v))
      (set! v (shr.trap v 8))
      (set! i (add.trap i 1)))
    out))

(defn i128.to_le_bytes [self i128] (array u8 16)
  (let
    [^:mut out (the (array u8 16) (make (array u8 16))), ^:mut v (the u128 (cast u128 self)),
      ^:mut i (the usize 0)]
    (while (lt i 16)
      (set! (index out i) (cast u8 v))
      (set! v (shr.trap v 8))
      (set! i (add.trap i 1)))
    out))

(defn u16.to_le_bytes [self u16] (array u8 2)
  (let
    [^:mut out (the (array u8 2) (make (array u8 2))), ^:mut v (the u16 self),
      ^:mut i (the usize 0)]
    (while (lt i 2)
      (set! (index out i) (cast u8 v))
      (set! v (shr.trap v 8))
      (set! i (add.trap i 1)))
    out))

(defn u32.to_le_bytes [self u32] (array u8 4)
  (let
    [^:mut out (the (array u8 4) (make (array u8 4))), ^:mut v (the u32 self),
      ^:mut i (the usize 0)]
    (while (lt i 4)
      (set! (index out i) (cast u8 v))
      (set! v (shr.trap v 8))
      (set! i (add.trap i 1)))
    out))

(defn u64.to_le_bytes [self u64] (array u8 8)
  (let
    [^:mut out (the (array u8 8) (make (array u8 8))), ^:mut v (the u64 self),
      ^:mut i (the usize 0)]
    (while (lt i 8)
      (set! (index out i) (cast u8 v))
      (set! v (shr.trap v 8))
      (set! i (add.trap i 1)))
    out))

(defn u128.to_le_bytes [self u128] (array u8 16)
  (let
    [^:mut out (the (array u8 16) (make (array u8 16))), ^:mut v (the u128 self),
      ^:mut i (the usize 0)]
    (while (lt i 16)
      (set! (index out i) (cast u8 v))
      (set! v (shr.trap v 8))
      (set! i (add.trap i 1)))
    out))

(defn u16.to_be_bytes [self u16] (array u8 2)
  (let
    [^:mut out (the (array u8 2) (make (array u8 2))), ^:mut v (the u16 self),
      ^:mut i (the usize 0)]
    (while (lt i 2)
      (set! (index out (sub.trap 1 i)) (cast u8 v))
      (set! v (shr.trap v 8))
      (set! i (add.trap i 1)))
    out))

(defn u32.to_be_bytes [self u32] (array u8 4)
  (let
    [^:mut out (the (array u8 4) (make (array u8 4))), ^:mut v (the u32 self),
      ^:mut i (the usize 0)]
    (while (lt i 4)
      (set! (index out (sub.trap 3 i)) (cast u8 v))
      (set! v (shr.trap v 8))
      (set! i (add.trap i 1)))
    out))

(defn u64.to_be_bytes [self u64] (array u8 8)
  (let
    [^:mut out (the (array u8 8) (make (array u8 8))), ^:mut v (the u64 self),
      ^:mut i (the usize 0)]
    (while (lt i 8)
      (set! (index out (sub.trap 7 i)) (cast u8 v))
      (set! v (shr.trap v 8))
      (set! i (add.trap i 1)))
    out))

(defn u16.from_le_bytes [bytes (array u8 2)] u16
  (or (cast u16 (index bytes 0)) (shl.mask (cast u16 (index bytes 1)) 8)))

(defn u32.from_le_bytes [bytes (array u8 4)] u32
  (let [^:mut out (the u32 0), ^:mut i (the usize 4)]
    (while (gt i 0)
      (set! i (sub.trap i 1))
      (set! out (or (shl.mask out 8) (cast u32 (index bytes i)))))
    out))

(defn u64.from_le_bytes [bytes (array u8 8)] u64
  (let [^:mut out (the u64 0), ^:mut i (the usize 8)]
    (while (gt i 0)
      (set! i (sub.trap i 1))
      (set! out (or (shl.mask out 8) (cast u64 (index bytes i)))))
    out))

(defn u128.from_le_bytes [bytes (array u8 16)] u128
  (let [^:mut out (the u128 0), ^:mut i (the usize 16)]
    (while (gt i 0)
      (set! i (sub.trap i 1))
      (set! out (or (shl.mask out 8) (cast u128 (index bytes i)))))
    out))

(defn i32.from_le_bytes [bytes (array u8 4)] i32
  (cast i32 (u32.from_le_bytes bytes)))

(defn i64.from_le_bytes [bytes (array u8 8)] i64
  (cast i64 (u64.from_le_bytes bytes)))

(defn i128.from_le_bytes [bytes (array u8 16)] i128
  (cast i128 (u128.from_le_bytes bytes)))

(defn u16.from_be_bytes [bytes (array u8 2)] u16
  (or (shl.mask (cast u16 (index bytes 0)) 8) (cast u16 (index bytes 1))))

(defn u32.from_be_bytes [bytes (array u8 4)] u32
  (let [^:mut out (the u32 0), ^:mut i (the usize 0)]
    (while (lt i 4)
      (set! out (or (shl.mask out 8) (cast u32 (index bytes i))))
      (set! i (add.trap i 1)))
    out))

(defn u64.from_be_bytes [bytes (array u8 8)] u64
  (let [^:mut out (the u64 0), ^:mut i (the usize 0)]
    (while (lt i 8)
      (set! out (or (shl.mask out 8) (cast u64 (index bytes i))))
      (set! i (add.trap i 1)))
    out))

(defn i32.from_be_bytes [bytes (array u8 4)] i32
  (cast i32 (u32.from_be_bytes bytes)))

(defn i64.from_be_bytes [bytes (array u8 8)] i64
  (cast i64 (u64.from_be_bytes bytes)))

(defn i64.unsigned_abs [self i64] u64
  (if (lt self 0) (sub.wrap 0 (cast u64 self)) (cast u64 self)))

(defn i128.unsigned_abs [self i128] u128
  (if (lt self 0) (sub.wrap 0 (cast u128 self)) (cast u128 self)))

(defn i64.wrapping_neg [self i64] i64
  (sub.wrap 0 self))

(defn i128.wrapping_neg [self i128] i128
  (sub.wrap 0 self))

(defn u64.wrapping_neg [self u64] u64
  (sub.wrap 0 self))

(defn i64.wrapping_div [self i64, rhs i64] i64
  (if (if (eq self #i64 -9223372036854775808N) (eq rhs -1) false) self (div.trap self rhs)))

(defn i64.wrapping_rem [self i64, rhs i64] i64
  (if (eq rhs -1) 0 (rem.trap self rhs)))

(defn u32.count_ones [self u32] u32
  (let [^:mut v (the u32 self), ^:mut n (the u32 0)]
    (while (ne v 0)
      (set! n (add.trap n (and v 1)))
      (set! v (shr.trap v 1)))
    n))

(defn u32.leading_zeros [self u32] u32
  (let [^:mut n (the u32 0), ^:mut bit (the u32 #u32 2147483648)]
    (while (if (ne bit 0) (eq (and self bit) 0) false)
      (set! n (add.trap n 1))
      (set! bit (shr.trap bit 1)))
    n))

(defn u64.leading_zeros [self u64] u32
  (let [^:mut n (the u32 0), ^:mut bit (the u64 #u64 9223372036854775808N)]
    (while (if (ne bit 0) (eq (and self bit) 0) false)
      (set! n (add.trap n 1))
      (set! bit (shr.trap bit 1)))
    n))

(defn u64.trailing_zeros [self u64] u32
  (let [^:mut n (the u32 0), ^:mut bit (the u64 1)]
    (while (if (ne bit 0) (eq (and self bit) 0) false)
      (set! n (add.trap n 1))
      (set! bit (shl.mask bit 1)))
    n))

(defn u64.trailing_ones [self u64] u32
  (let [^:mut n (the u32 0), ^:mut bit (the u64 1)]
    (while (if (ne bit 0) (ne (and self bit) 0) false)
      (set! n (add.trap n 1))
      (set! bit (shl.mask bit 1)))
    n))

(defn u32.is_multiple_of [self u32, rhs u32] bool
  (if (eq rhs 0) (eq self 0) (eq (rem.trap self rhs) 0)))

(defn u64.is_multiple_of [self u64, rhs u64] bool
  (if (eq rhs 0) (eq self 0) (eq (rem.trap self rhs) 0)))

(defn u64.is_power_of_two [self u64] bool
  (if (ne self 0) (eq (and self (sub.trap self 1)) 0) false))

(defn u64.isolate_lowest_one [self u64] u64
  (and self (sub.wrap 0 self)))

(defn u64.div_ceil [self u64, rhs u64] u64
  (let [q (the u64 (div.trap self rhs))]
    (if (ne (rem.trap self rhs) 0) (add.trap q 1) q)))

(defn u32.min [self u32, other u32] u32
  (if (lt other self) other self))

(defn u64.min [self u64, other u64] u64
  (if (lt other self) other self))

(defn usize.min [self usize, other usize] usize
  (if (lt other self) other self))

(defn u64.max [self u64, other u64] u64
  (if (lt self other) other self))

(defn u8.is_ascii_uppercase [self u8] bool
  (if (ge self 65) (le self 90) false))

(defn u8.is_ascii_lowercase [self u8] bool
  (if (ge self 97) (le self 122) false))

(defn u8.is_ascii_digit [self u8] bool
  (if (ge self 48) (le self 57) false))

(defn u8.is_ascii_alphabetic [self u8] bool
  (if (if (ge self 65) (le self 90) false) true (if (ge self 97) (le self 122) false)))

(defn u8.is_ascii_alphanumeric [self u8] bool
  (if (if (ge self 65) (le self 90) false) true
    (if (if (ge self 97) (le self 122) false) true (if (ge self 48) (le self 57) false))))

(defn u8.is_ascii_hexdigit [self u8] bool
  (if (if (ge self 48) (le self 57) false) true
    (if (if (ge self 65) (le self 70) false) true (if (ge self 97) (le self 102) false))))

(defn u8.is_ascii_punctuation [self u8] bool
  (if (if (ge self 33) (le self 47) false) true
    (if (if (ge self 58) (le self 64) false) true
      (if (if (ge self 91) (le self 96) false) true (if (ge self 123) (le self 126) false)))))

(defn u8.to_ascii_lowercase [self u8] u8
  (if (if (ge self 65) (le self 90) false) (add.trap self 32) self))

(defn u8.eq_ignore_ascii_case [self u8, other (lease read u8)] bool
  (eq (u8.to_ascii_lowercase self) (u8.to_ascii_lowercase (deref other))))

(defn char32.is_ascii_whitespace [self char32] bool
  (if (eq self \u0020) true
    (if (eq self \u0009) true
      (if (eq self \u000a) true (if (eq self \u000c) true (eq self \u000d))))))

(defn slice.copy_from_slice [self (slice-mut u8), src (slice u8)] unit
  (if (ne (count self) (count src)) (trap))
  (let [^:mut i (the usize 0)]
    (while (lt i (count src))
      (set! (index self i) (index src i))
      (set! i (add.trap i 1)))))

(defn slice.starts_with [self (slice u8), needle (slice u8)] bool
  (let [^:mut same (the bool (le (count needle) (count self))), ^:mut i (the usize 0)]
    (while (if same (lt i (count needle)) false)
      (if (ne (index self i) (index needle i)) (set! same false))
      (set! i (add.trap i 1)))
    same))

(defn slice.ends_with [self (slice u8), needle (slice u8)] bool
  (if (gt (count needle) (count self)) false
    (slice.starts_with (subslice self (sub.trap (count self) (count needle))) needle)))

(defn slice.u32.first [self (slice u32)] (option (lease read u32))
  (if (eq (count self) 0)
    (make (option (lease read u32)))
    (make (option (lease read u32)) (borrow (index self 0)))))

(defn slice.u32.copy_from_slice [self (slice-mut u32), src (slice u32)] unit
  (if (ne (count self) (count src)) (trap))
  (let [^:mut i (the usize 0)]
    (while (lt i (count src))
      (set! (index self i) (index src i))
      (set! i (add.trap i 1)))))

(defn slice.slice-u8.contains [self (slice (slice u8)), x (lease read (slice u8))] bool
  (let [^:mut found (the bool false), ^:mut i (the usize 0)]
    (while (if (not found) (lt i (count self)) false)
      (let [e (the (slice u8) (index self i))]
        (if (if (eq (count e) (count (deref x))) (slice.starts_with e (deref x)) false)
          (set! found true)))
      (set! i (add.trap i 1)))
    found))

(defn slice.contains [self (slice u8), x (lease read u8)] bool
  (let [^:mut found (the bool false), ^:mut i (the usize 0)]
    (while (if (not found) (lt i (count self)) false)
      (if (eq (index self i) (deref x)) (set! found true))
      (set! i (add.trap i 1)))
    found))

(defn slice.copy_within [self (slice-mut u8), start usize, end usize, dest usize] unit
  (if
    (if (gt start end) true
      (if (gt end (count self)) true (gt dest (sub.trap (count self) (sub.trap end start)))))
    (trap))
  (if (le dest start)
    (let [^:mut i (the usize 0)]
      (while (lt i (sub.trap end start))
        (set! (index self (add.trap dest i)) (index self (add.trap start i)))
        (set! i (add.trap i 1))))
    (let [^:mut i (the usize (sub.trap end start))]
      (while (gt i 0)
        (set! i (sub.trap i 1))
        (set! (index self (add.trap dest i)) (index self (add.trap start i)))))))

(defn ptr.add [self (ptr u8), count usize] (ptr u8)
  (unsafe {:safety "Rust's ptr::add: the caller keeps the result inside the allocation"}
    (addr-of (index self count))))

(defn slice.as_ptr [self (slice u8)] (ptr u8)
  (addr-of (index self 0)))

(defn i64.saturating_neg [self i64] i64
  (sub.sat (the i64 0) self))

(defn usize.is_multiple_of [self usize, rhs usize] bool
  (if (eq rhs 0) (eq self 0) (eq (rem.trap self rhs) 0)))

(defn i128.checked_sub [self i128, rhs i128] (option i128)
  (let [r (the i128 (sub.wrap self rhs))]
    (if (lt (and (xor self rhs) (xor self r)) 0)
      (make (option i128))
      (make (option i128) r))))

(defn i64.abs [self i64] i64
  (if (lt self 0) (sub.trap 0 self) self))

(defn i64.checked_sub [self i64, rhs i64] (option i64)
  (let [r (the i64 (sub.wrap self rhs))]
    (if (lt (and (xor self rhs) (xor self r)) 0)
      (make (option i64))
      (make (option i64) r))))

(defn i64.div_euclid [self i64, rhs i64] i64
  (let [q (the i64 (div.trap self rhs)), r (the i64 (rem.trap self rhs))]
    (if (lt r 0)
      (if (gt rhs 0) (sub.trap q 1) (add.trap q 1))
      q)))

(defn i64.rem_euclid [self i64, rhs i64] i64
  (let [r (the i64 (if (if (eq self #i64 -9223372036854775808N) (eq rhs -1) false)
          (trap)
          (rem.trap self rhs)))]
    (if (lt r 0)
      (if (lt rhs 0) (sub.trap r rhs) (add.trap r rhs))
      r)))

(defn u64.checked_sub [self u64, rhs u64] (option u64)
  (if (lt self rhs) (make (option u64)) (make (option u64) (sub.wrap self rhs))))

(defn u128.checked_sub [self u128, rhs u128] (option u128)
  (if (lt self rhs) (make (option u128)) (make (option u128) (sub.wrap self rhs))))

(defn u8.is_ascii_whitespace [self u8] bool
  (if (eq self 32) true
    (if (eq self 9) true
      (if (eq self 10) true
        (if (eq self 12) true (eq self 13))))))

(defn slice.eq [self (slice u8), other (slice u8)] bool
  (if (eq (count self) (count other)) (slice.starts_with self other) false))

(defn slice.cmp [self (slice u8), other (slice u8)] i32
  (let [^:mut i (the usize 0),
      n (the usize (if (lt (count self) (count other)) (count self) (count other)))]
    (while (lt i n)
      (if (lt (index self i) (index other i)) (return -1))
      (if (gt (index self i) (index other i)) (return 1))
      (set! i (add.trap i 1)))
    (if (lt (count self) (count other)) -1
      (if (gt (count self) (count other)) 1 0))))

(defn u8.to_ascii_uppercase [self u8] u8
  (if (if (ge self 97) (le self 122) false) (sub.trap self 32) self))

(defn slice.eq_ignore_ascii_case [self (slice u8), other (slice u8)] bool
  (if (ne (count self) (count other)) (return false))
  (let [^:mut i (the usize 0), n (the usize (count self))]
    (while (lt i n)
      (if (ne (u8.to_ascii_uppercase (index self i)) (u8.to_ascii_uppercase (index other i)))
        (return false))
      (set! i (add.trap i 1)))
    true))

(defn slice.contains_slice [self (slice u8), needle (slice u8)] bool
  (if (eq (count needle) 0) true
    (if (gt (count needle) (count self)) false
      (let [^:mut found (the bool false),
          ^:mut i (the usize 0),
          limit (the usize (sub.trap (count self) (count needle)))]
        (while (if (not found) (le i limit) false)
          (if (slice.starts_with (subslice self i) needle) (set! found true))
          (set! i (add.trap i 1)))
        found))))

(defn slice.trim_ascii_start [self (slice u8)] (slice u8 :from self)
  (let [^:mut i (the usize 0)]
    (while (if (lt i (count self)) (u8.is_ascii_whitespace (index self i)) false)
      (set! i (add.trap i 1)))
    (subslice self i)))

(defn slice.trim_ascii_end [self (slice u8)] (slice u8 :from self)
  (let [^:mut end (the usize (count self))]
    (while (if (gt end 0) (u8.is_ascii_whitespace (index self (sub.trap end 1))) false)
      (set! end (sub.trap end 1)))
    (subslice self 0 end)))

(defn slice.trim_ascii [self (slice u8)] (slice u8 :from self)
  (slice.trim_ascii_end (slice.trim_ascii_start self)))

(defn slice.strip_prefix [self (slice u8), prefix (slice u8)] (option (slice u8 :from self))
  (if (slice.starts_with self prefix)
    (make (option (slice u8 :from self)) (subslice self (count prefix)))
    (make (option (slice u8 :from self)))))

(defn slice.strip_suffix [self (slice u8), suffix (slice u8)] (option (slice u8 :from self))
  (if (slice.ends_with self suffix)
    (make (option (slice u8 :from self))
      (subslice self 0 (sub.trap (count self) (count suffix))))
    (make (option (slice u8 :from self)))))

(defn str.starts_with [self str, pat str] bool
  (slice.starts_with (bytes self) (bytes pat)))

(defn str.ends_with [self str, pat str] bool
  (slice.ends_with (bytes self) (bytes pat)))

(defn str.contains [self str, pat str] bool
  (slice.contains_slice (bytes self) (bytes pat)))

(defn str.eq [self str, other str] bool
  (slice.eq (bytes self) (bytes other)))

(defn str.is_ascii [self str] bool
  (let [b (the (slice u8) (bytes self)), ^:mut ok (the bool true), ^:mut i (the usize 0)]
    (while (if ok (lt i (count b)) false)
      (if (ge (index b i) 128) (set! ok false))
      (set! i (add.trap i 1)))
    ok))

(defn slice.iter_count [self (slice u8)] usize
  (count self))

(defn slice.iter_position [self (slice u8), target u8] (option usize)
  (let [^:mut i (the usize 0), ^:mut out (the (option usize) (make (option usize)))]
    (while (if (not (some? out)) (lt i (count self)) false)
      (if (eq (index self i) target) (set! out (make (option usize) i)))
      (set! i (add.trap i 1)))
    out))

(defn slice.iter_any_eq [self (slice u8), target u8] bool
  (some? (slice.iter_position self target)))

(defn slice.iter_all_eq [self (slice u8), target u8] bool
  (let [^:mut ok (the bool true), ^:mut i (the usize 0)]
    (while (if ok (lt i (count self)) false)
      (if (ne (index self i) target) (set! ok false))
      (set! i (add.trap i 1)))
    ok))

(defn slice.iter_sum_u64 [self (slice u8)] u64
  (let [^:mut acc (the u64 0), ^:mut i (the usize 0)]
    (while (lt i (count self))
      (set! acc (add.wrap acc (cast u64 (index self i))))
      (set! i (add.trap i 1)))
    acc))

(defn option.u8.unwrap_or [self (option u8), default u8] u8
  (if-some [v self] v default))

(defn option.u32.unwrap_or [self (option u32), default u32] u32
  (if-some [v self] v default))

(defn option.usize.unwrap_or [self (option usize), default usize] usize
  (if-some [v self] v default))

(defn option.u32.is_some_and_gt [self (option u32), limit u32] bool
  (if-some [v self] (gt v limit) false))

(defn result.u32.unwrap_or [self (result u32 i32), default u32] u32
  (if (eq (tag self) :ok) (field self ok.0) default))

(defn result.usize.unwrap_or [self (result usize i32), default usize] usize
  (if (eq (tag self) :ok) (field self ok.0) default))

(defn result.u32.ok [self (result u32 i32)] (option u32)
  (if (eq (tag self) :ok) (make (option u32) (field self ok.0)) (make (option u32))))

(defn result.u32.err [self (result u32 i32)] (option i32)
  (if (eq (tag self) :err) (make (option i32) (field self err.0)) (make (option i32))))

(defn u8.cast_signed [self u8] i8
  (cast i8 self))

(defn u16.cast_signed [self u16] i16
  (cast i16 self))

(defn u32.cast_signed [self u32] i32
  (cast i32 self))

(defn u64.cast_signed [self u64] i64
  (cast i64 self))

(defn u128.cast_signed [self u128] i128
  (cast i128 self))

(defn i64.cast_unsigned [self i64] u64
  (cast u64 self))

(defn i32.min [self i32, other i32] i32
  (if (lt self other) self other))

(defn i32.max [self i32, other i32] i32
  (if (gt self other) self other))

(defn usize.max [self usize, other usize] usize
  (if (gt self other) self other))

(defn u32.clamp [self u32, lo u32, hi u32] u32
  (if (lt self lo) lo (if (gt self hi) hi self)))

(defn usize.clamp [self usize, lo usize, hi usize] usize
  (if (lt self lo) lo (if (gt self hi) hi self)))

(defn usize.checked_add [self usize, rhs usize] (option usize)
  (let [sum (the usize (add.wrap self rhs))]
    (if (lt sum self) (make (option usize)) (make (option usize) sum))))

(defn usize.checked_mul [self usize, rhs usize] (option usize)
  (if (eq self 0) (make (option usize) 0)
    (let [p (the usize (mul.wrap self rhs))]
      (if (eq (div.trap p self) rhs) (make (option usize) p) (make (option usize))))))

(defn usize.div_ceil [self usize, rhs usize] usize
  (let [d (the usize (div.trap self rhs)), r (the usize (rem.trap self rhs))]
    (if (gt r 0) (add.trap d 1) d)))

(defn u128.div_ceil [self u128, rhs u128] u128
  (let [d (the u128 (div.trap self rhs)), r (the u128 (rem.trap self rhs))]
    (if (gt r 0) (add.trap d 1) d)))

(defn u32.wrapping_neg [self u32] u32
  (sub.wrap 0 self))

(defn u64.wrapping_add_signed [self u64, rhs i64] u64
  (add.wrap self (cast u64 rhs)))

(defn i32.unsigned_abs [self i32] u32
  (if (lt self 0) (sub.wrap 0 (cast u32 self)) (cast u32 self)))

(defn i32.rem_euclid [self i32, rhs i32] i32
  (let [r (the i32 (rem.trap self rhs))]
    (if (lt r 0) (if (lt rhs 0) (sub.trap r rhs) (add.trap r rhs)) r)))

(defn i128.rem_euclid [self i128, rhs i128] i128
  (let [r (the i128 (rem.trap self rhs))]
    (if (lt r 0) (if (lt rhs 0) (sub.trap r rhs) (add.trap r rhs)) r)))

(defn u32.rotate_left [self u32, n u32] u32
  (let [k (the u32 (and n 31))]
    (if (eq k 0) self (or (shl.mask self k) (shr.mask self (sub.wrap 32 k))))))

(defn u32.rotate_right [self u32, n u32] u32
  (let [k (the u32 (and n 31))]
    (if (eq k 0) self (or (shr.mask self k) (shl.mask self (sub.wrap 32 k))))))

(defn u64.rotate_left [self u64, n u32] u64
  (let [k (the u64 (and (cast u64 n) 63))]
    (if (eq k 0) self (or (shl.mask self k) (shr.mask self (sub.wrap 64 k))))))

(defn u64.rotate_right [self u64, n u32] u64
  (let [k (the u64 (and (cast u64 n) 63))]
    (if (eq k 0) self (or (shr.mask self k) (shl.mask self (sub.wrap 64 k))))))

(defn u16.swap_bytes [self u16] u16
  (or (shl.mask (and self 255) 8)
    (shr.mask self 8)))

(defn u32.swap_bytes [self u32] u32
  (or (or (shl.mask (and self 255) 24)
      (shl.mask (and self 65280) 8))
    (or (shr.mask (and self 16711680) 8)
      (shr.mask self 24))))

(defn u64.swap_bytes [self u64] u64
  (let [lo (the u32 (u32.swap_bytes (cast u32 self))),
      hi (the u32 (u32.swap_bytes (cast u32 (shr.mask self 32))))]
    (or (shl.mask (cast u64 lo) 32) (cast u64 hi))))

(defn u8.count_ones [self u8] u32
  (let [^:mut v (the u8 self), ^:mut c (the u32 0)]
    (while (ne v 0)
      (set! c (add.trap c (cast u32 (and v 1))))
      (set! v (shr.mask v 1)))
    c))

(defn u64.count_ones [self u64] u32
  (let [^:mut v (the u64 self), ^:mut c (the u32 0)]
    (while (ne v 0)
      (set! c (add.trap c (cast u32 (and v 1))))
      (set! v (shr.mask v 1)))
    c))

(defn u32.trailing_zeros [self u32] u32
  (if (eq self 0) 32
    (let [^:mut v (the u32 self), ^:mut c (the u32 0)]
      (while (eq (and v 1) 0)
        (set! c (add.trap c 1))
        (set! v (shr.mask v 1)))
      c)))

(defn u128.leading_zeros [self u128] u32
  (if (eq self 0) 128
    (let [^:mut v (the u128 self), ^:mut c (the u32 0)]
      (while (lt c 128)
        (if (ne (and (shr.mask v (sub.wrap 127 c)) 1) 0)
          (return c))
        (set! c (add.trap c 1)))
      c)))

(defn f64.is_finite [self f64] bool
  (ne (and (cast.bits u64 self) 0x7ff0000000000000) 0x7ff0000000000000))

(defn slice.as_slice [self (slice u8)] (slice u8 :from self)
  self)

(defn slice.first [self (slice u8)] (option u8)
  (if (eq (count self) 0) (make (option u8)) (make (option u8) (index self 0))))

(defn slice.get [self (slice u8), i usize] (option u8)
  (if (lt i (count self)) (make (option u8) (index self i)) (make (option u8))))

(defn slice.split_first [self (slice u8)] (option (tuple u8 (slice u8 :from self)))
  (if (eq (count self) 0)
    (make (option (tuple u8 (slice u8 :from self))))
    (make (option (tuple u8 (slice u8 :from self)))
      (make (tuple u8 (slice u8 :from self)) (index self 0) (subslice self 1 (count self))))))

(defn slice.u32.contains [self (slice u32), target u32] bool
  (let [^:mut i (the usize 0)]
    (while (lt i (count self))
      (if (eq (index self i) target) (return true))
      (set! i (add.trap i 1)))
    false))
