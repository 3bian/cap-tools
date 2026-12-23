;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(lint unused-import {:code W003, :level :warning, :keep 1})
(view im [unit parent] (select [unit id] {:from node :where (eq head import)}))
(view iv [unit parent] (select [unit id] {:from node :join im :where (eq ordinal 2)}))
(view imp [unit atom n]
  (select [unit atom id]
    {:from node
      :join iv
      :where (and (eq kind symbol) (ne atom "*") (not (and (ge atom ":") (lt atom ";"))))}))
(view v [unit n name x]
  (select [unit n atom n] {:from imp})
  (select [unit n atom id] {:from node :join imp :where (and (eq kind symbol) (ne id n))}))
(select [n name (count x)] {:from v :group-by [n name]})
