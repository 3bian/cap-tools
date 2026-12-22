;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(lint shadowed-var {:code W005, :level :off})
(view top [unit name]
  (select [unit name]
    {:from def
     :where (or (eq kind function) (eq kind def) (eq kind declare) (eq kind extern)
                (eq kind import) (eq kind mmio-import))}))
(select [node name] {:from def :join top :where (or (eq kind local) (eq kind param))})
