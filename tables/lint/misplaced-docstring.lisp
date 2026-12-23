;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(lint misplaced-docstring {:code W013, :level :warning})
(view strs [unit parent so sid]
  (select [unit parent ordinal id] {:from node :where (eq kind string)}))
(view dfs [unit parent] (select [unit id] {:from node :where (eq head defn)}))
(view ds [unit parent so sid] (select [unit parent so sid] {:from strs :join dfs}))
(select [sid] {:from node :join ds :where (gt ordinal so)})
