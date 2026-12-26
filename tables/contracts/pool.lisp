;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(ns pool {:contracts true})
(extern claim {:abi :rust, :retains :none} [count usize] (option u32))
(extern release {:abi :rust, :retains :none} [slot u32, count usize] unit)
(extern in_use {:abi :rust, :retains :none} [] usize)
(extern peak {:abi :rust, :retains :none} [] usize)
(extern reset_peak {:abi :rust, :retains :none} [] unit)
(extern find {:abi :rust, :retains :none} [first u32, count u32, number u64] (option u32))
(extern pick_victim {:abi :rust, :retains :none} [first u32, count u32, start u32] (tuple u32 u32))
(extern byte {:abi :rust, :retains :none} [slot u32, at usize] u8)
(extern set_byte {:abi :rust, :retains :none} [slot u32, at usize, value u8] unit)
(extern read {:abi :rust, :writes [into], :retains :none}
  [slot u32, at usize, into (slice-mut u8)] usize)
(extern write {:abi :rust, :reads [from], :retains :none}
  [slot u32, at usize, from (slice u8)] usize)
(extern write_dirty {:abi :rust, :reads [from], :retains :none}
  [slot u32, at usize, from (slice u8)] usize)
(extern fill {:abi :rust, :retains :none} [slot u32, at usize, count usize, value u8] unit)
(extern number {:abi :rust, :retains :none} [slot u32] u64)
(extern set_number {:abi :rust, :retains :none} [slot u32, number u64] unit)
(extern length {:abi :rust, :retains :none} [slot u32] usize)
(extern set_length {:abi :rust, :retains :none} [slot u32, length usize] unit)
(extern dirty {:abi :rust, :retains :none} [slot u32] bool)
(extern set_dirty {:abi :rust, :retains :none} [slot u32, dirty bool] unit)
