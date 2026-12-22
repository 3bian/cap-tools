;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(lint redundant-do {:code W007, :level :warning, :keep 1})
(view bodies [unit parent phead]
  (select [unit id head]
    {:from node
     :where (or (eq head defn) (eq head let) (eq head begin)
                (eq head loop) (eq head unsafe) (eq head while))}))
(view begins [unit parent id ordinal] (select [unit parent id ordinal] {:from node :where (eq head begin)}))
(select [id] {:from begins :join bodies :where (or (ne phead while) (ge ordinal 2))})
(view bg [unit parent] (select [unit id] {:from node :where (eq head begin)}))
(view c2 [unit parent x] (select [unit parent id] {:from node :where (eq ordinal 2)}))
(view v [unit n x] (select [unit parent parent] {:from bg}) (select [unit parent x] {:from c2 :join bg}))
(select [n (count x)] {:from v :group-by [n]})
