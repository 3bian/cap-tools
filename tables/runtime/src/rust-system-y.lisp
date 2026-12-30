;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(ns rust)

(record File [index_ u32])

(enum Access isize [Both 0, Read 1, Temporary 2, Write 3, Executable 4])

(enum Socket isize [Tcp 0, Unix 1])

(record System
  [start_ns u64,
    opened u64,
    given_active u64,
    pad (array u64 25)])

(record ArgPair [argc usize, argv (ptr (ptr u8))])

(record ClockPair [sec u64, nsec u64])

(extern __cap_open {:abi :c, :retains :none} [path (ptr u8), flags i32, mode i32] i64)
(extern __cap_read {:abi :c, :retains :none} [fd i32, buf (ptr u8), len usize] i64)
(extern __cap_write {:abi :c, :retains :none} [fd i32, buf (ptr u8), len usize] i64)
(extern __cap_seek {:abi :c, :retains :none} [fd i32, offset i64, whence i32] i64)
(extern __cap_close {:abi :c, :retains :none} [fd i32] i64)
(extern __cap_remove {:abi :c, :retains :none} [path (ptr u8)] i64)
(extern __cap_arguments {:abi :c, :retains :none} [] ArgPair)
(extern __cap_exit {:abi :c, :retains :none} [status i32] never)
(extern __cap_clock {:abi :c, :retains :none} [] ClockPair)
(extern __cap_spawn {:abi :c, :retains :none}
  [path (ptr u8), argv (ptr (ptr u8)), envp (ptr (ptr u8))] i64)
(extern __cap_is_terminal {:abi :c, :retains :none} [fd i32] i32)

(def ^:const O_RDONLY i32 0)
(def ^:const O_WRONLY i32 1)
(def ^:const O_RDWR i32 2)
(def ^:const O_CREAT i32 64)
(def ^:const O_EXCL i32 128)
(def ^:const O_TRUNC i32 512)
(def ^:const MODE_FILE i32 438)
(def ^:const MODE_EXEC i32 511)
(def ^:const MODE_TMP i32 384)
(def ^:const SEEK_SET i32 0)
(def ^:const SEEK_END i32 2)
(def ^:const SYS_EINTR i64 -4)
(def ^:const SYS_EEXIST i64 -17)
(def ^:const SYS_ENAMETOOLONG i32 36)

(def ^:const SYS_MAX_FDS usize 256)
(def ^:const SYS_PATH_MAX usize 4096)
(def ^:const SYS_ARGS_MAX usize 512)
(def ^:const SYS_ARGS_BYTES usize 65536)

(def ^{:private true :mut true} sys_fd_open (array bool 256) (make (array bool 256)))
(def ^{:private true :mut true} sys_fd_since (array u64 256) (make (array u64 256)))
(def ^{:private true :mut true} sys_fd_pid (array i32 256) (make (array i32 256)))
(def ^{:private true :mut true} sys_termios_saved (array bool 256) (make (array bool 256)))
(def ^{:private true :mut true} sys_termios_orig (array u8 16384) (make (array u8 16384)))
(def ^{:private true :mut true} sys_tmp_seq u64 0)
(def ^{:private true :mut true} sys_path_buf (array u8 4096) (make (array u8 4096)))
(def ^{:private true :mut true} sys_path_buf2 (array u8 4096) (make (array u8 4096)))
(def ^{:private true :mut true} sys_given_buf (array u8 65536) (make (array u8 65536)))
(def ^{:private true :mut true} sys_given_starts (array usize 513) (make (array usize 513)))
(def ^{:private true :mut true} sys_given_count usize 0)
(def ^{:private true :mut true} sys_spawn_buf (array u8 65536) (make (array u8 65536)))
(def ^{:private true :mut true} sys_spawn_argv (array (ptr u8) 514) (make (array (ptr u8) 514)))
(def ^{:private true :mut true} sys_spawn_envp (array (ptr u8) 258) (make (array (ptr u8) 258)))
(def ^{:private true :mut true} sys_poll_fds (array u8 2048) (make (array u8 2048)))
(def ^{:private true :mut true} sys_sock_addr (array u8 128) (make (array u8 128)))

(defn sys_now_ns {:private true} [] u64
  (let [p (the ClockPair (__cap_clock))]
    (add.wrap (mul.wrap (field p sec) #u64 1000000000) (field p nsec))))

(defn sys_copy_cpath {:private true} [src (slice u8)] bool
  (let [n (the usize (count src))]
    (if (ge n SYS_PATH_MAX)
      (return false))
    (let [^:mut i (the usize 0)]
      (unsafe {:safety "single-threaded Linux-user runtime scratch path buffer"}
        (while (lt i n)
          (set! (index sys_path_buf i) (index src i))
          (set! i (add.trap i 1)))
        (set! (index sys_path_buf n) 0)))
    true))

(defn sys_format_tmp {:private true} [seq u64] unit
  (let [prefix (the (slice u8) (bytes "/tmp/cap-rv64-tmp-")),
      plen (the usize (count prefix)),
      ^:mut digits (the (array u8 24) (make (array u8 24))),
      ^:mut dlen (the usize 0),
      ^:mut v (the u64 seq)]
    (if (eq v 0)
      (begin
        (set! (index digits 0) 48)
        (set! dlen 1))
      (while (gt v 0)
        (set! (index digits dlen) (add.trap 48 (cast u8 (rem.trap v 10))))
        (set! v (div.trap v 10))
        (set! dlen (add.trap dlen 1))))
    (unsafe {:safety "single-threaded Linux-user runtime scratch path buffer"}
      (let [^:mut i (the usize 0)]
        (while (lt i plen)
          (set! (index sys_path_buf i) (index prefix i))
          (set! i (add.trap i 1)))
        (let [^:mut j (the usize 0)]
          (while (lt j dlen)
            (set! (index sys_path_buf (add.trap plen j))
              (index digits (sub.trap (sub.trap dlen 1) j)))
            (set! j (add.trap j 1))))
        (set! (index sys_path_buf (add.trap plen dlen)) 0))))
  unit)

(defn sys_copy_cstr {:private true} [s (ptr u8), dst (lease write (slice u8))] usize
  (let [^:mut len (the usize 0),
      cap (the usize (count (deref dst)))]
    (unsafe
      {:safety "valid NUL-terminated argv string from kernel; caller lent writable buffer"}
      (if (gt cap 0)
        (let [p (the (ptr u8) (addr-of (index (deref dst) 0)))]
          (while (ne (index s len) 0)
            (if (lt len cap)
              (set! (index p len) (index s len)))
            (set! len (add.trap len 1))))
        (while (ne (index s len) 0)
          (set! len (add.trap len 1)))))
    len))

(defn sys_errno {:private true} [r i64] i32
  (cast i32 (sub.wrap 0 r)))

(defn System.new [] System
  (make System
    {:start_ns (sys_now_ns),
      :opened 0,
      :given_active 0,
      :pad (make (array u64 25))}))

(defn System.take [self (lease write System)] System
  (let [old (the System (deref self))]
    (set! (deref self) (System.new))
    old))

(defn System.keep_in_memory [self (lease write System), path (lease read (slice u8))] bool
  false)

(defn sys_ptr_valid {:private true :naked true} [p (ptr u8)] bool
  (asm []
    (ytagr a0 a0)
    (jalr zero ra 0)))

(defn sys_ptr_add {:private true :naked true} [p (ptr u8), off usize] (ptr u8)
  (asm []
    (yadd a0 a0 a1)
    (jalr zero ra 0)))

(defn sys_u64_as_u8 {:private true :naked true} [p (ptr u64)] (ptr u8)
  (asm []
    (jalr zero ra 0)))

(defn sys_mmap {:private true :naked true} [len usize] (ptr u8)
  (asm []
    (addi a1 a0 0)
    (addi a0 zero 0)
    (addi a2 zero 3)
    (addi a3 zero 34)
    (addi a4 zero -1)
    (addi a5 zero 0)
    (addi a7 zero 222)
    (ecall)
    (jalr zero ra 0)))

(defn sys_munmap {:private true :naked true} [addr (ptr u8), len usize] i64
  (asm []
    (addi a7 zero 215)
    (ecall)
    (jalr zero ra 0)))

(defn sys_call_on_stack {:private true :naked true}
  [stack_top (ptr u8), self (lease write System), entry (fn [(lease write System)] i32)] i32
  (asm []
    (yaddi a0 a0 -32)
    (sy sp (mem a0 0))
    (sy ra (mem a0 16))
    (ymv sp a0)
    (ymv a0 a1)
    (jalr ra a2 0)
    (ly ra (mem sp 16))
    (ly sp (mem sp 0))
    (jalr zero ra 0)))

(defn sys_fsync {:private true :naked true} [fd i32] i64
  (asm []
    (addi a7 zero 82)
    (ecall)
    (jalr zero ra 0)))

(defn sys_getpid {:private true :naked true} [] i64
  (asm []
    (addi a7 zero 172)
    (ecall)
    (jalr zero ra 0)))

(defn System.run_with_stack
  [self (lease write System), nbytes usize, entry (fn [(lease write System)] i32)] i32
  (let [min_sz (the usize 8388608),
      req (the usize (if (lt nbytes min_sz) min_sz nbytes)),
      len (the usize (and (add.wrap req 4095) (not (the usize 4095)))),
      mapped (the (ptr u8) (sys_mmap len))]
    (if (not (sys_ptr_valid mapped))
      (return (entry self)))
    (let [top (the (ptr u8) (sys_ptr_add mapped len)),
        status (the i32 (sys_call_on_stack top self entry)),
        _ (the i64 (sys_munmap mapped len))]
      status)))

(defn System.run_tool [self (lease write System), entry (fn [(lease write System)] i32)] i32
  (System.run_with_stack self 67108864 entry))

(defn System.sync [self (lease write System), file File] (result unit i32)
  (let [r (the i64 (sys_fsync (cast i32 (field file index_))))]
    (if (lt r 0)
      (make (result unit i32) [:err (sys_errno r)])
      (make (result unit i32) [:ok unit]))))

(defn System.arguments [self (lease read System), idx usize, buffer (lease write (slice u8))]
  (option usize)
  (if (ne (field (deref self) given_active) 0)
    (unsafe {:safety "single-threaded Linux-user given arguments table"}
      (if (ge idx sys_given_count)
        (return (make (option usize))))
      (let [start (the usize (index sys_given_starts idx)),
          end (the usize (index sys_given_starts (add.trap idx 1))),
          len (the usize (sub.trap end start)),
          cap (the usize (count (deref buffer))),
          n (the usize (if (lt len cap) len cap)),
          ^:mut i (the usize 0)]
        (if (gt n 0)
          (let [p (the (ptr u8) (addr-of (index (deref buffer) 0)))]
            (while (lt i n)
              (set! (index p i) (index sys_given_buf (add.trap start i)))
              (set! i (add.trap i 1)))))
        (return (make (option usize) len)))))
  (let [p (the ArgPair (__cap_arguments))]
    (if (ge idx (field p argc))
      (return (make (option usize))))
    (let [s (the (ptr u8) (unsafe {:safety "idx < argc from kernel"}
            (index (field p argv) idx)))]
      (make (option usize) (sys_copy_cstr s buffer)))))

(defn System.set_arguments [self (lease write System), list (lease read (slice (slice u8)))]
  unit
  (let [total (the usize (count (deref list))),
      n (the usize (if (lt total SYS_ARGS_MAX) total SYS_ARGS_MAX)),
      ^:mut pos (the usize 0),
      ^:mut i (the usize 0)]
    (unsafe {:safety "single-threaded Linux-user given arguments table"}
      (set! (index sys_given_starts 0) 0)
      (while (lt i n)
        (let [arg (the (slice u8) (index (deref list) i)),
            alen (the usize (count arg)),
            ^:mut j (the usize 0)]
          (while (if (lt j alen) (lt pos SYS_ARGS_BYTES) false)
            (set! (index sys_given_buf pos) (index arg j))
            (set! pos (add.trap pos 1))
            (set! j (add.trap j 1)))
          (set! i (add.trap i 1))
          (set! (index sys_given_starts i) pos)))
      (set! sys_given_count i))
    (set! (field (deref self) given_active) 1))
  unit)

(defn System.clear_arguments [self (lease write System)] unit
  (set! (field (deref self) given_active) 0)
  unit)

(defn System.clock [self (lease read System)] u64
  (sub.wrap (sys_now_ns) (field (deref self) start_ns)))

(defn System.close [self (lease write System), file File] unit
  (let [fd (the u32 (field file index_))]
    (if (lt fd 3)
      (return unit))
    (let [u (the usize (cast usize fd))]
      (if (lt u SYS_MAX_FDS)
        (unsafe {:safety "single-threaded Linux-user fd table"}
          (set! (index sys_fd_open u) false))))
    (let [_ (the i64 (__cap_close (cast i32 fd)))]
      unit)))

(defn System.close_since [self (lease write System), mark u64] unit
  (let [^:mut fd (the usize 3)]
    (while (lt fd SYS_MAX_FDS)
      (let [close_it (the bool
            (unsafe {:safety "single-threaded Linux-user fd table"}
              (if (index sys_fd_open fd)
                (ge (index sys_fd_since fd) mark)
                false)))]
        (if close_it
          (System.close self (make File {:index_ (cast u32 fd)}))))
      (set! fd (add.trap fd 1))))
  unit)

(defn System.exit [self (lease write System), status i32] never
  (__cap_exit status))

(defn System.is_terminal [self (lease read System), file File] bool
  (ne (__cap_is_terminal (cast i32 (field file index_))) 0))

(defn System.mark [self (lease read System)] u64
  (field (deref self) opened))

(defn System.open [self (lease write System), path (lease read (slice u8)), access Access]
  (result File i32)
  (if (eq access Access.Temporary)
    (let [^:mut attempt (the u32 0)]
      (while (lt attempt 100)
        (let [seq (the u64
              (unsafe {:safety "single-threaded Linux-user temp sequence"}
                (set! sys_tmp_seq (add.wrap sys_tmp_seq 1))
                sys_tmp_seq))]
          (sys_format_tmp seq)
          (let [fd (the i64
                (unsafe {:safety "sys_path_buf holds NUL-terminated temp path"}
                  (__cap_open (addr-of (index sys_path_buf 0))
                    (or (or O_RDWR O_CREAT) O_EXCL)
                    MODE_TMP)))]
            (if (ge fd 0)
              (begin
                (let [_ (the i64
                      (unsafe {:safety "unlink open temp file immediately"}
                        (__cap_remove (addr-of (index sys_path_buf 0)))))]
                  unit)
                (let [u (the usize (cast usize fd)),
                    m (the u64 (field (deref self) opened))]
                  (if (lt u SYS_MAX_FDS)
                    (unsafe {:safety "single-threaded Linux-user fd table"}
                      (set! (index sys_fd_open u) true)
                      (set! (index sys_fd_since u) m)))
                  (set! (field (deref self) opened) (add.wrap m 1))
                  (return (make (result File i32) [:ok (make File {:index_ (cast u32 fd)})]))))
              (if (ne fd SYS_EEXIST)
                (return (make (result File i32) [:err (sys_errno fd)]))))))
        (set! attempt (add.trap attempt 1)))
      (return (make (result File i32) [:err 17]))))
  (if (not (sys_copy_cpath (deref path)))
    (return (make (result File i32) [:err SYS_ENAMETOOLONG])))
  (let [flags (the i32
        (if (eq access Access.Read) O_RDONLY
          (if (eq access Access.Write) (or (or O_WRONLY O_CREAT) O_TRUNC)
            (if (eq access Access.Executable) (or (or O_WRONLY O_CREAT) O_TRUNC)
              (or O_RDWR O_CREAT))))),
      mode (the i32
        (if (eq access Access.Read) 0
          (if (eq access Access.Executable) MODE_EXEC MODE_FILE))),
      fd (the i64
        (unsafe {:safety "sys_path_buf holds NUL-terminated path"}
          (__cap_open (addr-of (index sys_path_buf 0)) flags mode)))]
    (if (lt fd 0)
      (return (make (result File i32) [:err (sys_errno fd)])))
    (let [u (the usize (cast usize fd)),
        m (the u64 (field (deref self) opened))]
      (if (lt u SYS_MAX_FDS)
        (unsafe {:safety "single-threaded Linux-user fd table"}
          (set! (index sys_fd_open u) true)
          (set! (index sys_fd_since u) m)))
      (set! (field (deref self) opened) (add.wrap m 1))
      (make (result File i32) [:ok (make File {:index_ (cast u32 fd)})]))))

(defn System.open_files [self (lease read System)] usize
  (let [^:mut n (the usize 0),
      ^:mut fd (the usize 3)]
    (unsafe {:safety "single-threaded Linux-user fd table"}
      (while (lt fd SYS_MAX_FDS)
        (if (index sys_fd_open fd)
          (set! n (add.trap n 1)))
        (set! fd (add.trap fd 1))))
    n))

(defn System.process [self (lease read System)] u32
  (cast u32 (sys_getpid)))

(defn System.program [self (lease read System), buffer (lease write (slice u8))] (option usize)
  (let [p (the ArgPair (__cap_arguments))]
    (if (eq (field p argc) 0)
      (return (make (option usize))))
    (let [s (the (ptr u8) (unsafe {:safety "argc > 0 from kernel"}
            (index (field p argv) 0)))]
      (make (option usize) (sys_copy_cstr s buffer)))))

(defn System.read [self (lease write System), file File, buffer (lease write (slice u8))]
  (result usize i32)
  (let [len (the usize (count (deref buffer)))]
    (if (eq len 0)
      (return (make (result usize i32) [:ok 0])))
    (let [fd (the i32 (cast i32 (field file index_)))]
      (while true
        (let [r (the i64
              (unsafe {:safety "non-empty slice buffer"}
                (__cap_read fd (addr-of (index (deref buffer) 0)) len)))]
          (if (ne r SYS_EINTR)
            (if (lt r 0)
              (return (make (result usize i32) [:err (sys_errno r)]))
              (return (make (result usize i32) [:ok (cast usize r)])))))))
    (make (result usize i32) [:err -1])))

(defn System.write [self (lease write System), file File, data (lease read (slice u8))]
  (result unit i32)
  (let [total (the usize (count (deref data))),
      fd (the i32 (cast i32 (field file index_))),
      ^:mut done (the usize 0)]
    (while (lt done total)
      (let [r (the i64
            (unsafe {:safety "done < total so slice element exists"}
              (__cap_write fd (addr-of (index (deref data) done)) (sub.trap total done))))]
        (if (eq r SYS_EINTR)
          unit
          (if (lt r 0)
            (return (make (result unit i32) [:err (sys_errno r)]))
            (if (eq r 0)
              (return (make (result unit i32) [:err -1]))
              (set! done (add.trap done (cast usize r))))))))
    (make (result unit i32) [:ok unit])))

(defn System.seek [self (lease write System), file File, position u64] (result unit i32)
  (let [r (the i64 (__cap_seek (cast i32 (field file index_)) (cast i64 position) SEEK_SET))]
    (if (lt r 0)
      (make (result unit i32) [:err (sys_errno r)])
      (make (result unit i32) [:ok unit]))))

(defn System.remove [self (lease write System), path (lease read (slice u8))] (result unit i32)
  (if (not (sys_copy_cpath (deref path)))
    (return (make (result unit i32) [:err SYS_ENAMETOOLONG])))
  (let [r (the i64
        (unsafe {:safety "sys_path_buf holds NUL-terminated path"}
          (__cap_remove (addr-of (index sys_path_buf 0)))))]
    (if (lt r 0)
      (make (result unit i32) [:err (sys_errno r)])
      (make (result unit i32) [:ok unit]))))

(defn System.size [self (lease write System), path (lease read (slice u8))] (result u64 i32)
  (if (not (sys_copy_cpath (deref path)))
    (return (make (result u64 i32) [:err SYS_ENAMETOOLONG])))
  (let [fd (the i64
        (unsafe {:safety "sys_path_buf holds NUL-terminated path"}
          (__cap_open (addr-of (index sys_path_buf 0)) O_RDONLY 0)))]
    (if (lt fd 0)
      (return (make (result u64 i32) [:err (sys_errno fd)])))
    (let [sz (the i64 (__cap_seek (cast i32 fd) 0 SEEK_END)),
        _ (the i64 (__cap_close (cast i32 fd)))]
      (if (lt sz 0)
        (make (result u64 i32) [:err (sys_errno sz)])
        (make (result u64 i32) [:ok (cast u64 sz)])))))

(defn System.spawn
  [self (lease write System), program (lease read (slice u8)),
    arguments (lease read (slice (slice u8)))]
  (result i32 i32)
  (let [plen (the usize (count (deref program))),
      argc (the usize (count (deref arguments)))]
    (if (if (ge plen SYS_ARGS_BYTES) true (gt argc SYS_ARGS_MAX))
      (return (make (result i32 i32) [:err SYS_ENAMETOOLONG])))
    (let [^:mut pos (the usize 0)]
      (unsafe {:safety "single-threaded Linux-user spawn scratch buffers"}
        (set! (index sys_spawn_argv 0) (addr-of (index sys_spawn_buf 0)))
        (let [^:mut j (the usize 0)]
          (while (lt j plen)
            (set! (index sys_spawn_buf pos) (index (deref program) j))
            (set! pos (add.trap pos 1))
            (set! j (add.trap j 1))))
        (set! (index sys_spawn_buf pos) 0)
        (set! pos (add.trap pos 1))
        (let [^:mut i (the usize 0)]
          (while (lt i argc)
            (let [arg (the (slice u8) (index (deref arguments) i)),
                alen (the usize (count arg))]
              (if (ge (add.trap pos alen) SYS_ARGS_BYTES)
                (return (make (result i32 i32) [:err SYS_ENAMETOOLONG])))
              (set! (index sys_spawn_argv (add.trap i 1))
                (addr-of (index sys_spawn_buf pos)))
              (let [^:mut k (the usize 0)]
                (while (lt k alen)
                  (set! (index sys_spawn_buf pos) (index arg k))
                  (set! pos (add.trap pos 1))
                  (set! k (add.trap k 1))))
              (set! (index sys_spawn_buf pos) 0)
              (set! pos (add.trap pos 1)))
            (set! i (add.trap i 1))))
        (set! (index sys_spawn_argv (add.trap argc 1)) (cast.ptr (ptr u8) 0))
        (set! (index sys_spawn_envp 0) (cast.ptr (ptr u8) 0))
        (let [r (the i64
              (__cap_spawn
                (addr-of (index sys_spawn_buf 0))
                (addr-of (index sys_spawn_argv 0))
                (addr-of (index sys_spawn_envp 0))))]
          (if (lt r 0)
            (make (result i32 i32) [:err (sys_errno r)])
            (make (result i32 i32) [:ok (cast i32 r)])))))))

(defn sys_mkdirat {:private true :naked true} [path (ptr u8)] i64
  (asm []
    (ymv a1 a0)
    (addi a0 zero -100)
    (addi a2 zero 493)
    (addi a7 zero 34)
    (ecall)
    (jalr zero ra 0)))

(defn sys_symlinkat {:private true :naked true} [target (ptr u8), link (ptr u8)] i64
  (asm []
    (ymv a2 a1)
    (addi a1 zero -100)
    (addi a7 zero 36)
    (ecall)
    (jalr zero ra 0)))

(defn sys_nanosleep {:private true :naked true} [req (ptr u8)] i64
  (asm []
    (addi a1 zero 0)
    (addi a7 zero 101)
    (ecall)
    (jalr zero ra 0)))

(defn sys_ioctl {:private true :naked true} [fd i32, req u64, arg (ptr u8)] i64
  (asm []
    (addi a7 zero 29)
    (ecall)
    (jalr zero ra 0)))

(defn sys_ppoll {:private true :naked true} [fds (ptr u8), nfds usize, tmo (ptr u8)] i64
  (asm []
    (addi a3 zero 0)
    (addi a4 zero 8)
    (addi a7 zero 73)
    (ecall)
    (jalr zero ra 0)))

(defn sys_socket {:private true :naked true} [domain i32, kind i32, proto i32] i64
  (asm []
    (addi a7 zero 198)
    (ecall)
    (jalr zero ra 0)))

(defn sys_bind {:private true :naked true} [fd i32, addr (ptr u8), len u32] i64
  (asm []
    (addi a7 zero 200)
    (ecall)
    (jalr zero ra 0)))

(defn sys_listen {:private true :naked true} [fd i32, backlog i32] i64
  (asm []
    (addi a7 zero 201)
    (ecall)
    (jalr zero ra 0)))

(defn sys_accept {:private true :naked true} [fd i32, addr (ptr u8), len (ptr u32)] i64
  (asm []
    (addi a7 zero 202)
    (ecall)
    (jalr zero ra 0)))

(defn sys_connect {:private true :naked true} [fd i32, addr (ptr u8), len u32] i64
  (asm []
    (addi a7 zero 203)
    (ecall)
    (jalr zero ra 0)))

(defn sys_getsockname {:private true :naked true} [fd i32, addr (ptr u8), len (ptr u32)] i64
  (asm []
    (addi a7 zero 204)
    (ecall)
    (jalr zero ra 0)))

(defn sys_setsockopt {:private true :naked true}
  [fd i32, level i32, opt i32, val (ptr u8), len u32] i64
  (asm []
    (addi a7 zero 208)
    (ecall)
    (jalr zero ra 0)))

(defn sys_pipe2 {:private true :naked true} [fds (ptr i32), flags i32] i64
  (asm []
    (addi a7 zero 59)
    (ecall)
    (jalr zero ra 0)))

(defn sys_fork_exec_pipe {:private true :naked true}
  [path (ptr u8), argv (ptr (ptr u8)), envp (ptr (ptr u8)), rd_fd i32, wr_fd i32] i64
  (asm []
    (yaddi sp sp -80)
    (sy a0 (mem sp 0))
    (sy a1 (mem sp 16))
    (sy a2 (mem sp 32))
    (sw a3 (mem sp 48))
    (sw a4 (mem sp 52))
    (addi a0 zero 17)
    (addi a1 zero 0)
    (addi a2 zero 0)
    (addi a3 zero 0)
    (addi a4 zero 0)
    (addi a7 zero 220)
    (ecall)
    (bne a0 zero .Lpiped.parent)
    (lw a0 (mem sp 48))
    (addi a7 zero 57)
    (ecall)
    (lw a0 (mem sp 52))
    (addi a1 zero 1)
    (addi a2 zero 0)
    (addi a7 zero 24)
    (ecall)
    (lw a0 (mem sp 52))
    (addi a1 zero 2)
    (addi a2 zero 0)
    (addi a7 zero 24)
    (ecall)
    (lw a0 (mem sp 52))
    (addi a7 zero 57)
    (ecall)
    (ly a0 (mem sp 0))
    (ly a1 (mem sp 16))
    (ly a2 (mem sp 32))
    (addi a7 zero 221)
    (ecall)
    (addi a0 zero 127)
    (addi a7 zero 94)
    (ecall)
    (label .Lpiped.parent)
    (yaddi sp sp 80)
    (jalr zero ra 0)))

(defn sys_wait4 {:private true :naked true} [pid i32, status_out (ptr i32)] i64
  (asm []
    (addi a2 zero 0)
    (addi a3 zero 0)
    (addi a7 zero 260)
    (ecall)
    (jalr zero ra 0)))

(defn sys_track_fd {:private true} [self (lease write System), fd i64] File
  (let [u (the usize (cast usize fd)),
      m (the u64 (field (deref self) opened))]
    (if (lt u SYS_MAX_FDS)
      (unsafe {:safety "single-threaded Linux-user fd table"}
        (set! (index sys_fd_open u) true)
        (set! (index sys_fd_since u) m)))
    (set! (field (deref self) opened) (add.wrap m 1))
    (make File {:index_ (cast u32 fd)})))

(defn sys_fill_sockaddr_in {:private true} [addr (slice u8)] u32
  (let [n (the usize (count addr)),
      ^:mut colon (the usize n),
      ^:mut i (the usize 0)]
    (while (lt i n)
      (if (eq (index addr i) 58)
        (set! colon i))
      (set! i (add.trap i 1)))
    (if (ge (add.trap colon 1) n)
      (return #u32 0))
    (let [^:mut port (the u32 #u32 0),
        ^:mut p (the usize (add.trap colon 1))]
      (while (lt p n)
        (let [c (the u8 (index addr p))]
          (if (or (lt c 48) (gt c 57))
            (return #u32 0))
          (set! port (add.trap (mul.trap port #u32 10) (cast u32 (sub.trap c 48))))
          (if (gt port #u32 65535)
            (return #u32 0)))
        (set! p (add.trap p 1)))
      (let [^:mut ip0 (the u8 127),
          ^:mut ip1 (the u8 0),
          ^:mut ip2 (the u8 0),
          ^:mut ip3 (the u8 1)]
        (if (eq colon 0)
          (begin
            (set! ip0 0)
            (set! ip1 0)
            (set! ip2 0)
            (set! ip3 0))
          (let [is_lh (the bool
                (if (eq colon 9)
                  (if (eq (index addr 0) 108)
                    (if (eq (index addr 1) 111)
                      (eq (index addr 8) 116)
                      false)
                    false)
                  false))]
            (if (not is_lh)
              (let [^:mut oct (the usize 0),
                  ^:mut cur (the u32 #u32 0),
                  ^:mut any (the bool false),
                  ^:mut k (the usize 0)]
                (while (lt k colon)
                  (let [c (the u8 (index addr k))]
                    (if (eq c 46)
                      (begin
                        (if (or (not any) (or (gt cur #u32 255) (ge oct 3)))
                          (return #u32 0))
                        (if (eq oct 0) (set! ip0 (cast u8 cur))
                          (if (eq oct 1) (set! ip1 (cast u8 cur))
                            (set! ip2 (cast u8 cur))))
                        (set! oct (add.trap oct 1))
                        (set! cur #u32 0)
                        (set! any false))
                      (begin
                        (if (or (lt c 48) (gt c 57))
                          (return #u32 0))
                        (set! cur (add.trap (mul.trap cur #u32 10) (cast u32 (sub.trap c 48))))
                        (set! any true))))
                  (set! k (add.trap k 1)))
                (if (or (not any) (or (gt cur #u32 255) (ne oct 3)))
                  (return #u32 0))
                (set! ip3 (cast u8 cur))))))
        (unsafe {:safety "single-threaded Linux-user sockaddr_in buffer"}
          (let [^:mut z (the usize 0)]
            (while (lt z 16)
              (set! (index sys_sock_addr z) 0)
              (set! z (add.trap z 1))))
          (set! (index sys_sock_addr 0) 2)
          (set! (index sys_sock_addr 1) 0)
          (set! (index sys_sock_addr 2) (cast u8 (shr.mask port #u32 8)))
          (set! (index sys_sock_addr 3) (cast u8 (and port #u32 255)))
          (set! (index sys_sock_addr 4) ip0)
          (set! (index sys_sock_addr 5) ip1)
          (set! (index sys_sock_addr 6) ip2)
          (set! (index sys_sock_addr 7) ip3))
        #u32 16))))

(defn sys_fill_sockaddr_un {:private true} [addr (slice u8)] u32
  (let [n (the usize (count addr))]
    (if (or (eq n 0) (ge n 108))
      (return #u32 0))
    (unsafe {:safety "single-threaded Linux-user sockaddr_un buffer"}
      (let [^:mut z (the usize 0)]
        (while (lt z 110)
          (set! (index sys_sock_addr z) 0)
          (set! z (add.trap z 1))))
      (set! (index sys_sock_addr 0) 1)
      (set! (index sys_sock_addr 1) 0)
      (let [^:mut i (the usize 0)]
        (while (lt i n)
          (set! (index sys_sock_addr (add.trap i 2)) (index addr i))
          (set! i (add.trap i 1)))))
    (cast u32 (add.trap n 3))))

(defn System.accept [self (lease write System), file File] (result File i32)
  (let [fd (the i32 (cast i32 (field file index_))),
      r (the i64 (sys_accept fd (cast.ptr (ptr u8) 0) (cast.ptr (ptr u32) 0)))]
    (if (lt r 0)
      (make (result File i32) [:err (sys_errno r)])
      (make (result File i32) [:ok (sys_track_fd self r)]))))

(defn System.connect [self (lease write System), address (lease read (slice u8)), socket Socket]
  (result File i32)
  (let [is_unix (the bool (eq socket Socket.Unix)),
      domain (the i32 (if is_unix 1 2)),
      alen (the u32 (if is_unix
          (sys_fill_sockaddr_un (deref address))
          (sys_fill_sockaddr_in (deref address))))]
    (if (eq alen #u32 0)
      (return (make (result File i32) [:err 22])))
    (let [fd (the i64 (sys_socket domain 1 0))]
      (if (lt fd 0)
        (return (make (result File i32) [:err (sys_errno fd)])))
      (let [r (the i64
            (unsafe {:safety "sys_sock_addr holds sockaddr"}
              (sys_connect (cast i32 fd) (addr-of (index sys_sock_addr 0)) alen)))]
        (if (lt r 0)
          (begin
            (let [_ (the i64 (__cap_close (cast i32 fd)))] unit)
            (return (make (result File i32) [:err (sys_errno r)]))))
        (make (result File i32) [:ok (sys_track_fd self fd)])))))

(defn System.listen [self (lease write System), address (lease read (slice u8)), socket Socket]
  (result File i32)
  (let [is_unix (the bool (eq socket Socket.Unix)),
      domain (the i32 (if is_unix 1 2)),
      alen (the u32 (if is_unix
          (sys_fill_sockaddr_un (deref address))
          (sys_fill_sockaddr_in (deref address))))]
    (if (eq alen #u32 0)
      (return (make (result File i32) [:err 22])))
    (if is_unix
      (if (sys_copy_cpath (deref address))
        (let [_ (the i64
              (unsafe {:safety "remove stale unix socket path if present"}
                (__cap_remove (addr-of (index sys_path_buf 0)))))]
          unit)))
    (let [fd (the i64 (sys_socket domain 1 0))]
      (if (lt fd 0)
        (return (make (result File i32) [:err (sys_errno fd)])))
      (if (not is_unix)
        (let [^:mut one (the (array u8 4) (make (array u8 4) 1 0 0 0)),
            _ (the i64
              (unsafe {:safety "SOL_SOCKET=1 SO_REUSEADDR=2"}
                (sys_setsockopt (cast i32 fd) 1 2 (addr-of (index one 0)) #u32 4)))]
          unit))
      (let [rb (the i64
            (unsafe {:safety "sys_sock_addr holds sockaddr"}
              (sys_bind (cast i32 fd) (addr-of (index sys_sock_addr 0)) alen)))]
        (if (lt rb 0)
          (begin
            (let [_ (the i64 (__cap_close (cast i32 fd)))] unit)
            (return (make (result File i32) [:err (sys_errno rb)]))))
        (let [rl (the i64 (sys_listen (cast i32 fd) 16))]
          (if (lt rl 0)
            (begin
              (let [_ (the i64 (__cap_close (cast i32 fd)))] unit)
              (return (make (result File i32) [:err (sys_errno rl)]))))
          (make (result File i32) [:ok (sys_track_fd self fd)]))))))

(defn System.local_port [self (lease read System), file File] (result u16 i32)
  (let [^:mut alen (the u32 #u32 16),
      r (the i64
        (unsafe {:safety "getsockname into sys_sock_addr"}
          (sys_getsockname (cast i32 (field file index_))
            (addr-of (index sys_sock_addr 0))
            (addr-of alen))))]
    (if (lt r 0)
      (return (make (result u16 i32) [:err (sys_errno r)])))
    (unsafe {:safety "sin_port at bytes 2..4 big-endian"}
      (let [hi (the u16 (cast u16 (index sys_sock_addr 2))),
          lo (the u16 (cast u16 (index sys_sock_addr 3)))]
        (make (result u16 i32) [:ok (or (shl.mask hi #u32 8) lo)])))))

(defn System.poll
  [self (lease write System), files (lease read (slice File)), ready (lease write (slice bool)),
    timeout u64]
  (result usize i32)
  (let [fc (the usize (count (deref files))),
      rc (the usize (count (deref ready))),
      n (the usize (if (lt fc rc) fc rc)),
      cnt (the usize (if (lt n 256) n 256))]
    (if (gt cnt 0)
      (unsafe {:safety "cnt <= count(ready), single-threaded pollfd buffer"}
        (let [rp (the (ptr bool) (addr-of (index (deref ready) 0))),
            ^:mut i (the usize 0)]
          (while (lt i cnt)
            (set! (index rp i) false)
            (let [fd (the u32 (field (index (deref files) i) index_)),
                off (the usize (mul.trap i 8))]
              (set! (index sys_poll_fds off) (cast u8 (and fd #u32 255)))
              (set! (index sys_poll_fds (add.trap off 1))
                (cast u8 (and (shr.mask fd #u32 8) #u32 255)))
              (set! (index sys_poll_fds (add.trap off 2))
                (cast u8 (and (shr.mask fd #u32 16) #u32 255)))
              (set! (index sys_poll_fds (add.trap off 3))
                (cast u8 (and (shr.mask fd #u32 24) #u32 255)))
              (set! (index sys_poll_fds (add.trap off 4)) 1)
              (set! (index sys_poll_fds (add.trap off 5)) 0)
              (set! (index sys_poll_fds (add.trap off 6)) 0)
              (set! (index sys_poll_fds (add.trap off 7)) 0))
            (set! i (add.trap i 1))))))
    (let [^:mut ts (the (array u64 2) (make (array u64 2) #u64 0 #u64 0)),
        has_tmo (the bool (ne timeout #u64 18446744073709551615N))]
      (if has_tmo
        (begin
          (set! (index ts 0) (div.trap timeout #u64 1000000000))
          (set! (index ts 1) (rem.trap timeout #u64 1000000000))))
      (let [tptr (the (ptr u8)
            (if has_tmo
              (unsafe {:safety "timespec on stack"}
                (sys_u64_as_u8 (addr-of (index ts 0))))
              (cast.ptr (ptr u8) 0))),
          r (the i64
            (unsafe {:safety "ppoll on sys_poll_fds"}
              (sys_ppoll (addr-of (index sys_poll_fds 0)) cnt tptr)))]
        (if (lt r 0)
          (if (eq r SYS_EINTR)
            (return (make (result usize i32) [:ok 0]))
            (return (make (result usize i32) [:err (sys_errno r)]))))
        (let [^:mut ready_n (the usize 0)]
          (if (gt cnt 0)
            (unsafe {:safety "cnt <= count(ready), read pollfd.revents"}
              (let [rp (the (ptr bool) (addr-of (index (deref ready) 0))),
                  ^:mut j (the usize 0)]
                (while (lt j cnt)
                  (let [off (the usize (mul.trap j 8)),
                      rev (the u8 (index sys_poll_fds (add.trap off 6)))]
                    (if (ne rev 0)
                      (begin
                        (set! (index rp j) true)
                        (set! ready_n (add.trap ready_n 1)))))
                  (set! j (add.trap j 1))))))
          (make (result usize i32) [:ok ready_n]))))))

(defn System.sleep [self (lease read System), nanoseconds u64] unit
  (if (eq nanoseconds #u64 0)
    (return unit))
  (let [^:mut ts (the (array u64 2) (make (array u64 2) #u64 0 #u64 0))]
    (set! (index ts 0) (div.trap nanoseconds #u64 1000000000))
    (set! (index ts 1) (rem.trap nanoseconds #u64 1000000000))
    (let [_ (the i64
          (unsafe {:safety "nanosleep timespec on stack"}
            (sys_nanosleep (sys_u64_as_u8 (addr-of (index ts 0))))))]
      unit))
  unit)

(defn System.spawn_piped
  [self (lease write System), program (lease read (slice u8)),
    arguments (lease read (slice (slice u8))), environment (lease read (slice (slice u8)))]
  (result File i32)
  (let [plen (the usize (count (deref program))),
      argc (the usize (count (deref arguments))),
      envc (the usize (count (deref environment)))]
    (if (or (ge plen SYS_ARGS_BYTES) (or (gt argc SYS_ARGS_MAX) (gt envc 256)))
      (return (make (result File i32) [:err SYS_ENAMETOOLONG])))
    (let [^:mut fds (the (array i32 2) (make (array i32 2) 0 0)),
        pr (the i64 (unsafe {:safety "pipe2 into 2-element i32 array"}
            (sys_pipe2 (addr-of (index fds 0)) 0)))]
      (if (lt pr 0)
        (return (make (result File i32) [:err (sys_errno pr)])))
      (let [rd_fd (the i32 (index fds 0)),
          wr_fd (the i32 (index fds 1)),
          ^:mut pos (the usize 0)]
        (unsafe {:safety "single-threaded Linux-user spawn_piped scratch buffers"}
          (set! (index sys_spawn_argv 0) (addr-of (index sys_spawn_buf 0)))
          (let [^:mut j (the usize 0)]
            (while (lt j plen)
              (set! (index sys_spawn_buf pos) (index (deref program) j))
              (set! pos (add.trap pos 1))
              (set! j (add.trap j 1))))
          (set! (index sys_spawn_buf pos) 0)
          (set! pos (add.trap pos 1))
          (let [^:mut i (the usize 0)]
            (while (lt i argc)
              (let [arg (the (slice u8) (index (deref arguments) i)),
                  alen (the usize (count arg))]
                (if (ge (add.trap pos alen) SYS_ARGS_BYTES)
                  (begin
                    (let [_ (the i64 (__cap_close rd_fd))] unit)
                    (let [_ (the i64 (__cap_close wr_fd))] unit)
                    (return (make (result File i32) [:err SYS_ENAMETOOLONG]))))
                (set! (index sys_spawn_argv (add.trap i 1))
                  (addr-of (index sys_spawn_buf pos)))
                (let [^:mut k (the usize 0)]
                  (while (lt k alen)
                    (set! (index sys_spawn_buf pos) (index arg k))
                    (set! pos (add.trap pos 1))
                    (set! k (add.trap k 1))))
                (set! (index sys_spawn_buf pos) 0)
                (set! pos (add.trap pos 1)))
              (set! i (add.trap i 1))))
          (set! (index sys_spawn_argv (add.trap argc 1)) (cast.ptr (ptr u8) 0))
          (let [^:mut e (the usize 0)]
            (while (lt e envc)
              (let [ev (the (slice u8) (index (deref environment) e)),
                  elen (the usize (count ev))]
                (if (ge (add.trap pos elen) SYS_ARGS_BYTES)
                  (begin
                    (let [_ (the i64 (__cap_close rd_fd))] unit)
                    (let [_ (the i64 (__cap_close wr_fd))] unit)
                    (return (make (result File i32) [:err SYS_ENAMETOOLONG]))))
                (set! (index sys_spawn_envp e)
                  (addr-of (index sys_spawn_buf pos)))
                (let [^:mut k (the usize 0)]
                  (while (lt k elen)
                    (set! (index sys_spawn_buf pos) (index ev k))
                    (set! pos (add.trap pos 1))
                    (set! k (add.trap k 1))))
                (set! (index sys_spawn_buf pos) 0)
                (set! pos (add.trap pos 1)))
              (set! e (add.trap e 1))))
          (set! (index sys_spawn_envp envc) (cast.ptr (ptr u8) 0))
          (let [pid (the i64
                (sys_fork_exec_pipe
                  (addr-of (index sys_spawn_buf 0))
                  (addr-of (index sys_spawn_argv 0))
                  (addr-of (index sys_spawn_envp 0))
                  rd_fd
                  wr_fd))]
            (let [_ (the i64 (__cap_close wr_fd))] unit)
            (if (lt pid 0)
              (begin
                (let [_ (the i64 (__cap_close rd_fd))] unit)
                (return (make (result File i32) [:err (sys_errno pid)]))))
            (let [u (the usize (cast usize rd_fd))]
              (if (lt u SYS_MAX_FDS)
                (set! (index sys_fd_pid u) (cast i32 pid))))
            (make (result File i32) [:ok (sys_track_fd self (cast i64 rd_fd))])))))))

(defn System.terminal_mode [self (lease write System), file File, raw bool] (result unit i32)
  (let [fd (the i32 (cast i32 (field file index_))),
      u (the usize (cast usize fd)),
      ^:mut buf (the (array u8 64) (make (array u8 64)))]
    (if (ge u SYS_MAX_FDS)
      (return (make (result unit i32) [:err 9])))
    (if raw
      (begin
        (let [rg (the i64 (unsafe {:safety "ioctl TCGETS into 64-byte buffer"}
                (sys_ioctl fd #u64 21505 (addr-of (index buf 0)))))]
          (if (lt rg 0)
            (return (make (result unit i32) [:err (sys_errno rg)]))))
        (unsafe {:safety "save original termios in sys_termios_orig[u*64..]"}
          (if (not (index sys_termios_saved u))
            (let [base (the usize (mul.trap u 64)),
                ^:mut i (the usize 0)]
              (while (lt i 64)
                (set! (index sys_termios_orig (add.trap base i)) (index buf i))
                (set! i (add.trap i 1)))
              (set! (index sys_termios_saved u) true))))
        (set! (index buf 12) (and (index buf 12) (not (the u8 11))))
        (set! (index buf 22) 0)
        (set! (index buf 23) 1)
        (let [rs (the i64 (unsafe {:safety "ioctl TCSETS raw mode"}
                (sys_ioctl fd #u64 21506 (addr-of (index buf 0)))))]
          (if (lt rs 0)
            (make (result unit i32) [:err (sys_errno rs)])
            (make (result unit i32) [:ok unit]))))
      (let [has_saved (the bool (unsafe {:safety "check saved termios"}
              (index sys_termios_saved u)))]
        (if (not has_saved)
          (return (make (result unit i32) [:ok unit])))
        (unsafe {:safety "restore original termios"}
          (let [base (the usize (mul.trap u 64)),
              ^:mut i (the usize 0)]
            (while (lt i 64)
              (set! (index buf i) (index sys_termios_orig (add.trap base i)))
              (set! i (add.trap i 1))))
          (set! (index sys_termios_saved u) false))
        (let [rs (the i64 (unsafe {:safety "ioctl TCSETS restore"}
                (sys_ioctl fd #u64 21506 (addr-of (index buf 0)))))]
          (if (lt rs 0)
            (make (result unit i32) [:err (sys_errno rs)])
            (make (result unit i32) [:ok unit])))))))

(defn System.make_directory [self (lease write System), path (lease read (slice u8))]
  (result unit i32)
  (let [n (the usize (count (deref path)))]
    (if (eq n 0)
      (return (make (result unit i32) [:ok unit])))
    (if (not (sys_copy_cpath (deref path)))
      (return (make (result unit i32) [:err SYS_ENAMETOOLONG])))
    (let [^:mut i (the usize 1)]
      (while (lt i n)
        (let [c (the u8 (unsafe {:safety "sys_path_buf holds path"}
                (index sys_path_buf i)))]
          (if (eq c 47)
            (unsafe {:safety "temporarily NUL-terminate parent prefix"}
              (set! (index sys_path_buf i) 0)
              (let [_ (the i64 (sys_mkdirat (addr-of (index sys_path_buf 0))))] unit)
              (set! (index sys_path_buf i) 47))))
        (set! i (add.trap i 1))))
    (let [r (the i64
          (unsafe {:safety "sys_path_buf holds NUL-terminated path"}
            (sys_mkdirat (addr-of (index sys_path_buf 0)))))]
      (if (or (ge r 0) (eq r SYS_EEXIST))
        (make (result unit i32) [:ok unit])
        (make (result unit i32) [:err (sys_errno r)])))))

(defn System.finish_child [self (lease write System), file File] (result i32 i32)
  (let [fd (the u32 (field file index_)),
      u (the usize (cast usize fd)),
      pid (the i32 (if (lt u SYS_MAX_FDS)
          (unsafe {:safety "read tracked child pid"}
            (let [p (the i32 (index sys_fd_pid u))]
              (set! (index sys_fd_pid u) 0)
              p))
          0))]
    (System.close self file)
    (if (le pid 0)
      (return (make (result i32 i32) [:err 10])))
    (let [^:mut st (the i32 0),
        r (the i64 (unsafe {:safety "wait4 status on stack"}
            (sys_wait4 pid (addr-of st))))]
      (if (lt r 0)
        (return (make (result i32 i32) [:err (sys_errno r)])))
      (let [sig (the i32 (and st 127))]
        (if (ne sig 0)
          (make (result i32 i32) [:ok (add.trap sig 128)])
          (make (result i32 i32) [:ok (and (shr.mask st #u32 8) 255)]))))))

(defn System.symlink
  [self (lease write System), target (lease read (slice u8)), link (lease read (slice u8))]
  (result unit i32)
  (let [tn (the usize (count (deref target))),
      ln (the usize (count (deref link)))]
    (if (or (ge tn SYS_PATH_MAX) (ge ln SYS_PATH_MAX))
      (return (make (result unit i32) [:err SYS_ENAMETOOLONG])))
    (if (not (sys_copy_cpath (deref target)))
      (return (make (result unit i32) [:err SYS_ENAMETOOLONG])))
    (let [^:mut i (the usize 0)]
      (unsafe {:safety "single-threaded Linux-user runtime scratch path buffer 2"}
        (while (lt i ln)
          (set! (index sys_path_buf2 i) (index (deref link) i))
          (set! i (add.trap i 1)))
        (set! (index sys_path_buf2 ln) 0)))
    (let [r (the i64
          (unsafe {:safety "sys_path_buf and sys_path_buf2 hold NUL-terminated paths"}
            (sys_symlinkat (addr-of (index sys_path_buf 0))
              (addr-of (index sys_path_buf2 0)))))]
      (if (ge r 0)
        (make (result unit i32) [:ok unit])
        (make (result unit i32) [:err (sys_errno r)])))))

(defn sys_fork_exec_stage {:private true :naked true}
  [path (ptr u8), argv (ptr (ptr u8)), envp (ptr (ptr u8)), in_fd i32, out_fd i32, close_fd i32] i64
  (asm []
    (yaddi sp sp -80)
    (sy a0 (mem sp 0))
    (sy a1 (mem sp 16))
    (sy a2 (mem sp 32))
    (sw a3 (mem sp 48))
    (sw a4 (mem sp 52))
    (sw a5 (mem sp 56))
    (addi a0 zero 17)
    (addi a1 zero 0)
    (addi a2 zero 0)
    (addi a3 zero 0)
    (addi a4 zero 0)
    (addi a7 zero 220)
    (ecall)
    (bne a0 zero .Lstage.parent)
    (lw a0 (mem sp 56))
    (blt a0 zero .Lstage.no_close)
    (addi a7 zero 57)
    (ecall)
    (label .Lstage.no_close)
    (lw a0 (mem sp 48))
    (blt a0 zero .Lstage.no_in)
    (addi a1 zero 0)
    (addi a2 zero 0)
    (addi a7 zero 24)
    (ecall)
    (lw a0 (mem sp 48))
    (addi a7 zero 57)
    (ecall)
    (label .Lstage.no_in)
    (lw a0 (mem sp 52))
    (blt a0 zero .Lstage.no_out)
    (addi a1 zero 1)
    (addi a2 zero 0)
    (addi a7 zero 24)
    (ecall)
    (lw a0 (mem sp 52))
    (addi a7 zero 57)
    (ecall)
    (label .Lstage.no_out)
    (ly a0 (mem sp 0))
    (ly a1 (mem sp 16))
    (ly a2 (mem sp 32))
    (addi a7 zero 221)
    (ecall)
    (addi a0 zero 127)
    (addi a7 zero 94)
    (ecall)
    (label .Lstage.parent)
    (yaddi sp sp 80)
    (jalr zero ra 0)))

(defn System.spawn_pipeline
  [self (lease write System), programs (lease read (slice (slice u8))),
    arguments (lease read (slice (slice u8))), ends (lease read (slice usize))]
  (result i32 i32)
  (let [n (the usize (count (deref programs))),
      ne (the usize (count (deref ends))),
      total_args (the usize (count (deref arguments)))]
    (if (eq n 0)
      (return (make (result i32 i32) [:ok 0])))
    (if (or (ne n ne) (gt n 8))
      (return (make (result i32 i32) [:err -1])))
    (let [^:mut pids (the (array i32 8) (make (array i32 8) 0 0 0 0 0 0 0 0)),
        ^:mut spawned (the usize 0),
        ^:mut prev_rd (the i32 -1),
        ^:mut arg_start (the usize 0),
        ^:mut idx (the usize 0),
        ^:mut failed (the i32 0)]
      (while (and (lt idx n) (eq failed 0))
        (let [prog (the (slice u8) (index (deref programs) idx)),
            plen (the usize (count prog)),
            arg_end (the usize (index (deref ends) idx)),
            ^:mut cur_rd (the i32 -1),
            ^:mut cur_wr (the i32 -1)]
          (if (or (lt arg_end arg_start) (gt arg_end total_args))
            (set! failed -1)
            (begin
              (let [argc (the usize (sub.trap arg_end arg_start))]
                (if (or (ge plen SYS_ARGS_BYTES) (gt argc SYS_ARGS_MAX))
                  (set! failed SYS_ENAMETOOLONG)
                  (begin
                    (if (lt (add.trap idx 1) n)
                      (let [^:mut fds (the (array i32 2) (make (array i32 2) 0 0)),
                          pr (the i64 (unsafe {:safety "pipe2 into 2-element i32 array"}
                              (sys_pipe2 (addr-of (index fds 0)) 0)))]
                        (if (lt pr 0)
                          (set! failed (sys_errno pr))
                          (begin
                            (set! cur_rd (index fds 0))
                            (set! cur_wr (index fds 1))))))
                    (if (eq failed 0)
                      (let [^:mut pos (the usize 0)]
                        (unsafe {:safety "single-threaded Linux-user spawn_pipeline scratch buffers"}
                          (set! (index sys_spawn_argv 0)
                            (addr-of (index sys_spawn_buf 0)))
                          (let [^:mut j (the usize 0)]
                            (while (lt j plen)
                              (set! (index sys_spawn_buf pos) (index prog j))
                              (set! pos (add.trap pos 1))
                              (set! j (add.trap j 1))))
                          (set! (index sys_spawn_buf pos) 0)
                          (set! pos (add.trap pos 1))
                          (let [^:mut a (the usize 0)]
                            (while (and (lt a argc) (eq failed 0))
                              (let [arg (the (slice u8)
                                    (index (deref arguments) (add.trap arg_start a))),
                                  alen (the usize (count arg))]
                                (if (ge (add.trap pos alen) SYS_ARGS_BYTES)
                                  (set! failed SYS_ENAMETOOLONG)
                                  (begin
                                    (set! (index sys_spawn_argv (add.trap a 1))
                                      (addr-of (index sys_spawn_buf pos)))
                                    (let [^:mut k (the usize 0)]
                                      (while (lt k alen)
                                        (set! (index sys_spawn_buf pos) (index arg k))
                                        (set! pos (add.trap pos 1))
                                        (set! k (add.trap k 1))))
                                    (set! (index sys_spawn_buf pos) 0)
                                    (set! pos (add.trap pos 1)))))
                              (set! a (add.trap a 1))))
                          (if (eq failed 0)
                            (begin
                              (set! (index sys_spawn_argv (add.trap argc 1)) (cast.ptr (ptr u8) 0))
                              (set! (index sys_spawn_envp 0) (cast.ptr (ptr u8) 0))
                              (let [pid (the i64
                                    (sys_fork_exec_stage
                                      (addr-of (index sys_spawn_buf 0))
                                      (addr-of (index sys_spawn_argv 0))
                                      (addr-of (index sys_spawn_envp 0))
                                      prev_rd
                                      cur_wr
                                      cur_rd))]
                                (if (lt pid 0)
                                  (set! failed (sys_errno pid))
                                  (begin
                                    (set! (index pids spawned) (cast i32 pid))
                                    (set! spawned (add.trap spawned 1))))))))))
                    (if (ge prev_rd 0)
                      (let [_ (the i64 (__cap_close prev_rd))] unit))
                    (if (ge cur_wr 0)
                      (let [_ (the i64 (__cap_close cur_wr))] unit))
                    (if (ne failed 0)
                      (begin
                        (if (ge cur_rd 0)
                          (let [_ (the i64 (__cap_close cur_rd))] unit))
                        (set! prev_rd -1))
                      (set! prev_rd cur_rd)))))))
          (set! arg_start arg_end)
          (set! idx (add.trap idx 1))))
      (if (ge prev_rd 0)
        (let [_ (the i64 (__cap_close prev_rd))] unit))
      (let [^:mut first_err (the i32 0),
          ^:mut w (the usize 0)]
        (while (lt w spawned)
          (let [^:mut st (the i32 0),
              wr (the i64 (unsafe {:safety "wait4 status on stack"}
                  (sys_wait4 (index pids w) (addr-of st))))]
            (if (lt wr 0)
              (if (eq first_err 0)
                (set! first_err (sys_errno wr)))
              (let [sig (the i32 (and st 127)),
                  code (the i32 (if (ne sig 0)
                      -1
                      (and (shr.mask st #u32 8) 255)))]
                (if (and (ne code 0) (eq first_err 0))
                  (set! first_err code)))))
          (set! w (add.trap w 1)))
        (if (ne failed 0)
          (make (result i32 i32) [:err failed])
          (make (result i32 i32) [:ok first_err]))))))
