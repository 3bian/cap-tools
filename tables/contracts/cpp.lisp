;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(ns cxx {:contracts true})
(extern _Znwj
  {:abi :c, :allocates true, :acquires :cxx-new, :destructor cxx/_ZdlPv, :returns :owned,
    :result-size (bytes n)}
  [n usize] (ptr u8))
(extern _Znaj
  {:abi :c, :allocates true, :acquires :cxx-new-array, :destructor cxx/_ZdaPv, :returns :owned,
    :result-size (bytes n)}
  [n usize] (ptr u8))
(extern _Znwm
  {:abi :c, :allocates true, :acquires :cxx-new, :destructor cxx/_ZdlPv, :returns :owned,
    :result-size (bytes n)}
  [n usize] (ptr u8))
(extern _Znam
  {:abi :c, :allocates true, :acquires :cxx-new-array, :destructor cxx/_ZdaPv, :returns :owned,
    :result-size (bytes n)}
  [n usize] (ptr u8))
(extern _ZdlPv {:abi :c, :releases :cxx-new, :nullable [p], :frees [p]} [p (ptr u8)] unit)
(extern _ZdaPv {:abi :c, :releases :cxx-new-array, :nullable [p], :frees [p]} [p (ptr u8)] unit)
(extern _ZdlPvj {:abi :c, :releases :cxx-new, :nullable [p], :frees [p]} [p (ptr u8), n usize]
  unit)
(extern _ZdlPvm {:abi :c, :releases :cxx-new, :nullable [p], :frees [p]} [p (ptr u8), n usize]
  unit)
(extern _ZdaPvj {:abi :c, :releases :cxx-new-array, :nullable [p], :frees [p]}
  [p (ptr u8), n usize] unit)
(extern _ZdaPvm {:abi :c, :releases :cxx-new-array, :nullable [p], :frees [p]}
  [p (ptr u8), n usize] unit)
(extern operator-new
  {:abi :c, :allocates true, :acquires :cxx-new, :destructor cxx/operator-delete,
    :returns :owned, :result-size (bytes n)}
  [n usize] (ptr u8))
(extern operator-new-array
  {:abi :c, :allocates true, :acquires :cxx-new-array, :destructor cxx/operator-delete-array,
    :returns :owned, :result-size (bytes n)}
  [n usize] (ptr u8))
(extern operator-delete {:abi :c, :releases :cxx-new, :nullable [p], :frees [p]} [p (ptr u8)]
  unit)
(extern operator-delete-array {:abi :c, :releases :cxx-new-array, :nullable [p], :frees [p]}
  [p (ptr u8)] unit)
