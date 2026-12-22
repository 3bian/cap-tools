;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(lint unused-binding {:code W001, :level :warning, :keep 1, :checked true})
(view u [unit n name x]
  (select [unit node name node]
    {:from def
     :where (and (or (eq kind local) (eq kind param))
                 (not (and (ge name "_") (lt name "`"))))})
  (select [unit def name node]
    {:from ref
     :where (and (eq kind local) (ne def 0) (not (and (ge name "_") (lt name "`"))))}))
(select [n name (count x)] {:from u :group-by [n name]})
