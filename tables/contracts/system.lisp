;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(ns system {:contracts true})
(import cap_common.system.file [File])
(import cap_common.system.access [Access])
(import cap_common.system.socket [Socket])
(deftype System (opaque System {:size 224, :align 8}))
(def ^:const TOOL_STACK usize 67108864)
(extern rust/System.keep_in_memory {:abi :rust, :reads [path], :retains :none}
  [self (lease write System), path (lease read (slice u8))] bool)
(extern rust/System.run_tool {:abi :rust, :retains :none}
  [self (lease write System), entry (fn [(lease write System)] i32)] i32)
(extern rust/System.sync {:abi :rust, :retains :none}
  [self (lease write System), file File] (result unit i32))
(extern rust/System.new {:abi :rust, :retains :none} [] System)
(extern rust/System.arguments {:abi :rust, :writes [buffer], :retains :none}
  [self (lease read System), index usize, buffer (lease write (slice u8))] (option usize))
(extern rust/System.clear_arguments {:abi :rust, :retains :none} [self (lease write System)]
  unit)
(extern rust/System.clock {:abi :rust, :retains :none} [self (lease read System)] u64)
(extern rust/System.close {:abi :rust, :retains :none} [self (lease write System), file File]
  unit)
(extern rust/System.close_since {:abi :rust, :retains :none}
  [self (lease write System), mark u64] unit)
(extern rust/System.exit {:abi :rust, :retains :none} [self (lease write System), status i32]
  never)
(extern rust/System.is_terminal {:abi :rust, :retains :none}
  [self (lease read System), file File] bool)
(extern rust/System.mark {:abi :rust, :retains :none} [self (lease read System)] u64)
(extern rust/System.open {:abi :rust, :reads [path], :retains :none}
  [self (lease write System), path (lease read (slice u8)), access Access] (result File i32))
(extern rust/System.open_files {:abi :rust, :retains :none} [self (lease read System)] usize)
(extern rust/System.process {:abi :rust, :retains :none} [self (lease read System)] u32)
(extern rust/System.program {:abi :rust, :writes [buffer], :retains :none}
  [self (lease read System), buffer (lease write (slice u8))] (option usize))
(extern rust/System.read {:abi :rust, :writes [buffer], :retains :none}
  [self (lease write System), file File, buffer (lease write (slice u8))] (result usize i32))
(extern rust/System.remove {:abi :rust, :reads [path], :retains :none}
  [self (lease write System), path (lease read (slice u8))] (result unit i32))
(extern rust/System.run_with_stack {:abi :rust, :retains :none}
  [self (lease write System), bytes usize, entry (fn [(lease write System)] i32)] i32)
(extern rust/System.seek {:abi :rust, :retains :none}
  [self (lease write System), file File, position u64] (result unit i32))
(extern rust/System.set_arguments {:abi :rust, :reads [list], :retains :none}
  [self (lease write System), list (lease read (slice (slice u8)))] unit)
(extern rust/System.spawn {:abi :rust, :reads [program arguments], :retains :none}
  [self (lease write System), program (lease read (slice u8)),
    arguments (lease read (slice (slice u8)))]
  (result i32 i32))
(extern rust/System.take {:abi :rust, :retains :none} [self (lease write System)] System)
(extern rust/System.write {:abi :rust, :reads [bytes], :retains :none}
  [self (lease write System), file File, bytes (lease read (slice u8))] (result unit i32))
(extern rust/System.accept {:abi :rust, :retains :none}
  [self (lease write System), file File] (result File i32))
(extern rust/System.connect {:abi :rust, :reads [address], :retains :none}
  [self (lease write System), address (lease read (slice u8)), socket Socket] (result File i32))
(extern rust/System.listen {:abi :rust, :reads [address], :retains :none}
  [self (lease write System), address (lease read (slice u8)), socket Socket] (result File i32))
(extern rust/System.local_port {:abi :rust, :retains :none}
  [self (lease read System), file File] (result u16 i32))
(extern rust/System.poll {:abi :rust, :reads [files], :writes [ready], :retains :none}
  [self (lease write System), files (lease read (slice File)), ready (lease write (slice bool)),
    timeout u64]
  (result usize i32))
(extern rust/System.size {:abi :rust, :reads [path], :retains :none}
  [self (lease write System), path (lease read (slice u8))] (result u64 i32))
(extern rust/System.sleep {:abi :rust, :retains :none}
  [self (lease read System), nanoseconds u64] unit)
(extern rust/System.spawn_piped
  {:abi :rust, :reads [program arguments environment], :retains :none}
  [self (lease write System), program (lease read (slice u8)),
    arguments (lease read (slice (slice u8))), environment (lease read (slice (slice u8)))]
  (result File i32))
(extern rust/System.terminal_mode {:abi :rust, :retains :none}
  [self (lease write System), file File, raw bool] (result unit i32))
(extern rust/System.make_directory {:abi :rust, :reads [path], :retains :none}
  [self (lease write System), path (lease read (slice u8))] (result unit i32))
(extern rust/System.finish_child {:abi :rust, :retains :none}
  [self (lease write System), file File] (result i32 i32))
(extern rust/System.symlink {:abi :rust, :reads [target link], :retains :none}
  [self (lease write System), target (lease read (slice u8)), link (lease read (slice u8))]
  (result unit i32))
(extern rust/System.spawn_pipeline {:abi :rust, :reads [programs arguments ends], :retains :none}
  [self (lease write System), programs (lease read (slice (slice u8))),
    arguments (lease read (slice (slice u8))), ends (lease read (slice usize))]
  (result i32 i32))
