;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(board cap_rv64
  {:cpu "rv64"
    :memory {:ram {:origin 0x80000000, :size 0x10000000}}
    :run {:target "rv64imac_zicsr_zifencei"
      :options ["--sbi" "--memory" "256MiB"]}})
