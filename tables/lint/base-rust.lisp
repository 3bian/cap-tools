;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(lint base-rust {:code W016, :level :error, :rust true})
(layout {:bands 7
         :one-public-type-per-file true
         :allow-child-chapters true
         :alphabetical [mod use const type impl impl-method fn dispatch-table]})
