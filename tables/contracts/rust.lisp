;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(ns rust_std {:contracts true})

(extern __rust_alloc {:abi :c, :returns :owned, :result-size (bytes size)}
  [size usize, align usize] (ptr u8))
(extern __rust_alloc_zeroed {:abi :c, :returns :owned, :result-size (bytes size)}
  [size usize, align usize] (ptr u8))
(extern __rust_dealloc {:abi :c, :frees [p]}
  [p (ptr u8), size usize, align usize] unit)
(extern __rust_realloc {:abi :c, :frees [p], :returns :owned, :result-size (bytes new_size)}
  [p (ptr u8), old_size usize, align usize, new_size usize] (ptr u8))
(extern __rust_alloc_error_handler {:abi :c, :retains :none}
  [size usize, align usize] never)

(extern rust/str.trim {:abi :rust, :retains :none}
  [self str] (str :from self))
(extern rust/str.trim_start {:abi :rust, :retains :none}
  [self str] (str :from self))
(extern rust/str.trim_end {:abi :rust, :retains :none}
  [self str] (str :from self))
(extern rust/str.strip_prefix {:abi :rust, :retains :none}
  [self str, pat str] (option (str :from self)))
(extern rust/str.strip_suffix {:abi :rust, :retains :none}
  [self str, pat str] (option (str :from self)))

(extern rust/panic_bounds_check {:abi :rust, :retains :none}
  [index usize, len usize] never)
(extern rust/panic_fmt {:abi :rust, :retains :none}
  [msg str] never)
(extern rust/begin_unwind {:abi :rust, :retains :none}
  [msg str] never)
(extern rust_eh_personality {:abi :c, :retains :none}
  [] i32)

(extern rust/Box.into_raw {:abi :rust, :retains :none}
  [b (own u8)] (ptr u8))
(extern rust/Box.from_raw {:abi :rust, :returns :owned}
  [p (ptr u8)] (own u8))
(extern rust/Rc.strong_count {:abi :rust, :retains :none}
  [r (lease read (shared u8))] usize)
(extern rust/Arc.strong_count {:abi :rust, :retains :none}
  [r (lease read (shared u8))] usize)

(deftype VecBytes (opaque VecBytes {:size 24, :align 8}))
(deftype OwnedString (opaque OwnedString {:size 24, :align 8}))
(extern rust/Vec.new {:abi :rust, :retains :none}
  [] VecBytes)
(extern rust/Vec.with_capacity {:abi :rust, :retains :none}
  [cap usize] VecBytes)
(extern rust/Vec.len {:abi :rust, :retains :none}
  [self (lease read VecBytes)] usize)
(extern rust/Vec.is_empty {:abi :rust, :retains :none}
  [self (lease read VecBytes)] bool)
(extern rust/Vec.push {:abi :rust, :retains :none}
  [self (lease write VecBytes), value u8] unit)
(extern rust/Vec.pop {:abi :rust, :retains :none}
  [self (lease write VecBytes)] (option u8))
(extern rust/Vec.clear {:abi :rust, :retains :none}
  [self (lease write VecBytes)] unit)
(extern rust/Vec.as_slice {:abi :rust, :retains :none}
  [self (lease read VecBytes)] (slice u8 :from self))
(extern rust/Vec.as_mut_slice {:abi :rust, :retains :none}
  [self (lease write VecBytes)] (slice-mut u8 :from self))

(extern rust/String.new {:abi :rust, :retains :none}
  [] OwnedString)
(extern rust/String.from {:abi :rust, :retains :none}
  [s str] OwnedString)
(extern rust/String.len {:abi :rust, :retains :none}
  [self (lease read OwnedString)] usize)
(extern rust/String.is_empty {:abi :rust, :retains :none}
  [self (lease read OwnedString)] bool)
(extern rust/String.push_str {:abi :rust, :retains :none}
  [self (lease write OwnedString), s str] unit)
(extern rust/String.as_str {:abi :rust, :retains :none}
  [self (lease read OwnedString)] (str :from self))

(extern rust/io.print {:abi :rust, :retains :none}
  [s str] unit)
(extern rust/io.eprint {:abi :rust, :retains :none}
  [s str] unit)

(extern rust/hint.spin_loop {:abi :rust, :retains :none}
  [] unit)
(extern rust/hint.unreachable_unchecked {:abi :rust, :retains :none}
  [] never)
