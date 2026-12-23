;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(lint missing-else-branch {:code W008, :level :warning, :keep 1})
(view ifs [unit parent] (select [unit id] {:from node :where (eq head if)}))
(view c3 [unit parent x] (select [unit parent id] {:from node :where (eq ordinal 3)}))
(view v [unit n x] (select [unit parent parent] {:from ifs})
  (select [unit parent x] {:from c3 :join ifs}))
(select [n (count x)] {:from v :group-by [n]})
