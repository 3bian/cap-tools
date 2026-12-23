;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(lint redundant-let {:code W006, :level :warning, :keep 1})
(view lets [unit parent oh] (select [unit id head] {:from node :where (eq head let)}))
(view i2 [unit parent ih]
  (select [unit parent head] {:from node :where (and (eq ordinal 2) (eq head let))}))
(view o [unit parent] (select [unit parent] {:from i2 :join lets :where (eq ih oh)}))
(view c3 [unit parent x] (select [unit parent id] {:from node :where (eq ordinal 3)}))
(view v [unit n x] (select [unit parent parent] {:from o})
  (select [unit parent x] {:from c3 :join o}))
(select [n (count x)] {:from v :group-by [n]})
