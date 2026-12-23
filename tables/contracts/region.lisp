;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(ns region {:contracts true})
(extern create {:abi :rust, :retains :none} [size usize] (option u32))
(extern free {:abi :rust, :retains :none} [region u32] unit)
(extern size {:abi :rust, :retains :none} [region u32] usize)
(extern grow {:abi :rust, :retains :none} [region u32, new_size usize] bool)
(extern live {:abi :rust, :retains :none} [] usize)
(extern byte {:abi :rust, :retains :none} [region u32, at usize] u8)
(extern set_byte {:abi :rust, :retains :none} [region u32, at usize, value u8] unit)
(extern read {:abi :rust, :writes [into], :retains :none}
  [region u32, at usize, into (slice-mut u8)] usize)
(extern write {:abi :rust, :reads [from], :retains :none}
  [region u32, at usize, from (slice u8)] usize)
(extern fill {:abi :rust, :retains :none} [region u32, at usize, count usize, value u8] unit)
(extern copy_within {:abi :rust, :retains :none} [region u32, from usize, to usize, count usize]
  unit)
(extern load {:abi :rust, :retains :none} [region u32, at usize, width usize] u64)
(extern store {:abi :rust, :retains :none} [region u32, at usize, width usize, value u64] unit)
