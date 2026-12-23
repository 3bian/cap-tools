;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(lint redundant-call {:code W014, :level :info})
(view casts [unit parent] (select [unit id] {:from node :where (eq head cast)}))
(view ct [unit parent tname]
  (select [unit parent atom] {:from node :join casts :where (eq ordinal 1)}))
(view ce [unit node parent]
  (select [unit id parent] {:from node :join casts :where (eq ordinal 2)}))
(select [parent] {:from ce :join [type_of ct] :where (eq type tname)})
