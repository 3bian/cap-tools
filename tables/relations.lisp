;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(relation file [id u64, path str, length u64, hash u64] {:key [id]})
(relation compilation [id u64, tool sym, version str, target str, command str]
  {:key [id]})
(relation node [unit u64, id u64, parent u64, ordinal u32, kind sym
               head sym, atom str, pre u64, post u64] {:key [unit id]})
(relation span [unit u64, node u64, file u64, start u64, end u64]
  {:key [unit node]})
(relation trivia [unit u64, file u64, kind sym, start u64, end u64]
  {:key [unit file start]})
(relation origin [unit u64, id u64, kind sym, parent u64, file u64
                 start u64, end u64, name str] {:key [unit id]})
(relation node_origin [unit u64, node u64, origin u64, role sym]
  {:key [unit node origin]})

(relation lease_point [unit u64, point u64, node u64, kind sym]
  {:key [unit point]})
(relation cfg_edge [unit u64, from u64, to u64] {:key [unit from to]})
(relation loan_issued_at [unit u64, origin str, loan u64, point u64]
  {:key [unit loan]})
(relation loan_killed_at [unit u64, loan u64, point u64]
  {:key [unit loan point]})
(relation loan_invalidated_at [unit u64, point u64, loan u64]
  {:key [unit point loan]})
(relation subset_base [unit u64, sub str, sup str, point u64]
  {:key [unit sub sup point]})
(relation region_live_at [unit u64, origin str, point u64]
  {:key [unit origin point]})
(relation lease_error [unit u64, code sym, loan u64, point u64]
  {:key [unit code loan point]})

(relation def [unit u64, node u64, name str, kind sym, scope str]
  {:key [unit node]})
(relation ref [unit u64, node u64, name str, kind sym, def u64]
  {:key [unit node]})
(relation type_of [unit u64, node u64, type str] {:key [unit node]})
(relation calls [unit u64, caller str, callee str, node u64]
  {:key [unit node]})

(relation verdict [unit u64, node u64, function str, kind sym, verdict sym, reason sym]
  {:key [unit node kind]})
(relation unsafe_region [unit u64, node u64, function str, ignores sym]
  {:key [unit node ignores]})

(relation insn [unit u64, node u64, object str, section str, offset u64]
  {:key [unit node]})
(relation addr_of [unit u64, node u64, offset u64] {:key [unit node]})

(relation rule_fired [unit u64, node u64, rule str, table sym]
  {:key [unit node rule]})
