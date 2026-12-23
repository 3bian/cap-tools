;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(lint unused-private-var {:code W002, :level :warning, :keep 1})
(view st [unit id even] (select [unit parent ordinal] {:from node :where (eq atom ":private")}))
(view sd [unit parent even] (select [unit parent even] {:from node :join st}))
(view nm [unit node atom even]
  (select [unit id atom even]
    {:from node :join sd :where (and (eq ordinal 1) (eq kind symbol))}))
(view fnn [unit node] (select [unit node] {:from def :where (eq kind function)}))
(view pf [unit n atom even]
  (select [unit node atom even]
    {:from nm :join fnn :where (not (and (ge atom "_") (lt atom "`")))}))
(view u [unit n name even x]
  (select [unit n atom even n] {:from pf})
  (select [unit n atom even id] {:from node :join pf :where (and (eq kind symbol) (ne id n))}))
(select [n name even (count x)] {:from u :group-by [n name even]})
