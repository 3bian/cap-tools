;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(lint old-shape {:code W015, :level :warning, :fix :old-shape})
(view l1 [unit parent old] (select [unit parent id] {:from node :where (and (eq kind list) (eq ordinal 1))}))
(view l2 [unit parent old] (select [unit parent id] {:from node :where (and (eq kind list) (eq ordinal 2))}))
(view lets [unit parent] (select [unit id] {:from node :where (eq head let)}))
(view b [unit form old] (select [unit parent old] {:from l1 :join lets}))
(select [form old] {:from b})
(view ifsome [unit parent] (select [unit id] {:from node :where (eq head if-some)}))
(view s [unit form paren] (select [unit parent old] {:from l1 :join ifsome}))
(select [form paren] {:from s})
(view tf [unit parent fhead]
  (select [unit id head]
    {:from node
     :where (and (eq parent id)
                 (or (eq head ns) (eq head declare) (eq head defn) (eq head record)
                     (eq head union) (eq head enum) (eq head variant) (eq head def)
                     (eq head extern) (eq head defmacro) (eq head asm-text)))}))
(view a [unit form old]
  (select [unit parent old] {:from l2 :join tf :where (ne fhead asm-text)})
  (select [unit parent old] {:from l1 :join tf :where (eq fhead asm-text)}))
(select [form old] {:from a})
