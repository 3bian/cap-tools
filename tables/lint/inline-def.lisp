;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(lint inline-def {:code W012, :level :warning, :keep 1})
(view defs [unit id parent head]
  (select [unit id parent head]
    {:from node
     :where (and (ne parent id)
                 (or (eq head defn) (eq head declare) (eq head def)
                     (eq head deftype) (eq head record) (eq head union) (eq head enum)
                     (eq head variant) (eq head extern) (eq head defmacro) (eq head import)))}))
(view ce [unit parent] (select [unit id] {:from node :where (eq head cond-expand)}))
(view cl [unit parent] (select [unit id] {:from node :join ce}))
(view v [unit n head x]
  (select [unit id head id] {:from defs})
  (select [unit id head parent] {:from defs :join cl}))
(select [n head (count x)] {:from v :group-by [n head]})
