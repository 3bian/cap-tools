;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(ns runtime.alloc_none)

(def ^:private HEAP usize 1048576)
(def ^{:mut true, :align 16, :private true} heap (array u8 1048576) (make (array u8 1048576)))
(def ^{:mut true, :private true} used usize 0)

(defn trap_9 {:private true} [] never
  (unsafe {:safety "raises T09 as a trap block does: the code in t0, then ebreak"}
    (asm [] (addi t0 zero 9) (ebreak)))
  (unreachable))

(defn take {:private true} [size usize, align usize] usize
  (let
    [align
      (the usize (if (if (eq align 0) true (ne (and align (sub.wrap align 1)) 0)) 1 align)),
      base (the usize (cast usize (addr-of (index heap 0)))),
      at
      (the usize
        (sub.wrap
          (and (add.wrap (add.wrap base used) (sub.wrap align 1))
            (xor (sub.wrap align 1) (sub.wrap (the usize 0) 1)))
          base))]
    (if (if (gt at HEAP) true (gt size (sub.wrap HEAP at))) (trap_9))
    (set! used (add.wrap at size))
    (add.wrap base at)))

(defn __cap_alloc {:abi :c} [size usize, align usize] usize
  (take size align))

(defn __cap_free {:abi :c} [owner usize] unit
  unit)
