;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(lint loop-without-recur {:code W011, :level :warning, :keep 1})
(view lx [unit parent lpre lpost]
  (select [unit id pre post] {:from node :where (eq head loop)}))
(view br [unit parent]
  (select [unit parent] {:from node :where (or (eq head break) (eq head return))}))
(view ex [unit lid lpre lpost] (select [unit parent lpre lpost] {:from br :join lx}))
(view ct [unit cpre] (select [unit pre] {:from node :where (eq head continue)}))
(view v [unit n c]
  (select [unit lid lid] {:from ex})
  (select [unit lid cpre] {:from ex :join ct :where (and (gt cpre lpre) (lt cpre lpost))}))
(select [n (count c)] {:from v :group-by [n]})
