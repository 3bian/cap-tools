;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(ns c {:contracts true})
(extern memcpy
  {:abi :c, :reads [src (bytes n)], :writes [dst (bytes n)], :retains :none, :returns dst}
  [dst (ptr u8), src (ptr u8), n usize] (ptr u8))
(extern memmove
  {:abi :c, :reads [src (bytes n)], :writes [dst (bytes n)], :retains :none, :returns dst}
  [dst (ptr u8), src (ptr u8), n usize] (ptr u8))
(extern memset {:abi :c, :writes [s (bytes n)], :retains :none, :returns s}
  [s (ptr u8), c i32, n usize] (ptr u8))
(extern memcmp {:abi :c, :reads [a (bytes n) b (bytes n)], :retains :none}
  [a (ptr u8), b (ptr u8), n usize] i32)
(extern malloc
  {:abi :c, :allocates true, :acquires :heap, :destructor c/free, :returns :owned,
    :result-size (bytes n)}
  [n usize] (ptr u8))
(extern calloc {:abi :c, :allocates true, :acquires :heap, :destructor c/free, :returns :owned}
  [count usize, size usize] (ptr u8))
(extern realloc
  {:abi :c, :allocates true, :acquires :heap, :releases :heap, :destructor c/free,
    :nullable [p], :frees [p], :returns :owned, :result-size (bytes n)}
  [p (ptr u8), n usize] (ptr u8))
(extern aligned_alloc
  {:abi :c, :allocates true, :acquires :heap, :destructor c/free, :returns :owned,
    :result-size (bytes size)}
  [align usize, size usize] (ptr u8))
(extern free {:abi :c, :releases :heap, :nullable [p], :frees [p]} [p (ptr u8)] unit)
(extern fopen
  {:abi :c, :zero-terminated [path mode], :acquires :file, :destructor c/fclose, :retains :none,
    :returns :owned}
  [path (ptr u8), mode (ptr u8)] (ptr u8))
(extern fdopen
  {:abi :c, :zero-terminated [mode], :acquires :file, :destructor c/fclose, :retains :none,
    :returns :owned}
  [fd i32, mode (ptr u8)] (ptr u8))
(extern freopen
  {:abi :c, :zero-terminated [path mode], :acquires :file, :releases :file,
    :destructor c/fclose, :nullable [path], :frees [stream], :retains :none, :returns :owned}
  [path (ptr u8), mode (ptr u8), stream (ptr u8)] (ptr u8))
(extern tmpfile
  {:abi :c, :acquires :file, :destructor c/fclose, :retains :none, :returns :owned} [] (ptr u8))
(extern fclose {:abi :c, :releases :file, :frees [stream], :retains :none} [stream (ptr u8)]
  i32)
(extern popen
  {:abi :c, :zero-terminated [cmd mode], :acquires :pipe, :destructor c/pclose, :retains :none,
    :returns :owned}
  [cmd (ptr u8), mode (ptr u8)] (ptr u8))
(extern pclose {:abi :c, :releases :pipe, :frees [stream], :retains :none} [stream (ptr u8)]
  i32)
(extern abort {:abi :c, :retains :none} [] never)
(extern exit {:abi :c, :retains :none} [status i32] never)
(extern putchar {:abi :c, :retains :none} [c i32] i32)
(extern getchar {:abi :c, :retains :none} [] i32)
(extern memchr {:abi :c, :reads [s (bytes n)], :retains :none, :returns s}
  [s (ptr u8), c i32, n usize] (ptr u8))
(extern memrchr {:abi :c, :reads [s (bytes n)], :retains :none, :returns s}
  [s (ptr u8), c i32, n usize] (ptr u8))
(extern memccpy
  {:abi :c, :reads [src (bytes n)], :writes [dst (bytes n)], :retains :none, :returns dst}
  [dst (ptr u8), src (ptr u8), c i32, n usize] (ptr u8))
(extern strlen {:abi :c, :zero-terminated [s], :retains :none} [s (ptr u8)] usize)
(extern strnlen {:abi :c, :zero-terminated [s], :reads [s (bytes n)], :retains :none}
  [s (ptr u8), n usize] usize)
(extern strcmp {:abi :c, :zero-terminated [a b], :retains :none} [a (ptr u8), b (ptr u8)] i32)
(extern strncmp
  {:abi :c, :zero-terminated [a b], :reads [a (bytes n) b (bytes n)], :retains :none}
  [a (ptr u8), b (ptr u8), n usize] i32)
(extern strcpy {:abi :c, :zero-terminated [dst src], :retains :none, :returns dst}
  [dst (ptr u8), src (ptr u8)] (ptr u8))
(extern strncpy
  {:abi :c, :zero-terminated [src], :reads [src (bytes n)], :writes [dst (bytes n)],
    :retains :none, :returns dst}
  [dst (ptr u8), src (ptr u8), n usize] (ptr u8))
(extern strlcpy {:abi :c, :zero-terminated [src], :writes [dst (bytes n)], :retains :none}
  [dst (ptr u8), src (ptr u8), n usize] usize)
(extern strcat {:abi :c, :zero-terminated [dst src], :retains :none, :returns dst}
  [dst (ptr u8), src (ptr u8)] (ptr u8))
(extern strchr {:abi :c, :zero-terminated [s], :retains :none, :returns s} [s (ptr u8), c i32]
  (ptr u8))
(extern strrchr {:abi :c, :zero-terminated [s], :retains :none, :returns s} [s (ptr u8), c i32]
  (ptr u8))
(extern strstr {:abi :c, :zero-terminated [s t], :retains :none, :returns s}
  [s (ptr u8), t (ptr u8)] (ptr u8))
(extern strdup
  {:abi :c, :zero-terminated [s], :allocates true, :acquires :heap, :destructor c/free,
    :retains :none, :returns :owned}
  [s (ptr u8)] (ptr u8))
(extern puts {:abi :c, :zero-terminated [s], :retains :none} [s (ptr u8)] i32)
(extern snprintf {:abi :c, :zero-terminated [fmt], :writes [dst (bytes n)], :retains :none}
  [dst (ptr u8), n usize, fmt (ptr u8)] i32)
(extern vsnprintf {:abi :c, :zero-terminated [fmt], :writes [dst (bytes n)], :retains :none}
  [dst (ptr u8), n usize, fmt (ptr u8), ap (ptr u8)] i32)
