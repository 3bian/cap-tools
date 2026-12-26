;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project linux-rv64-init
  {:target "rv64imac"
    :output :elf
    :flags ["-std" "gnu11" "-ffreestanding" "-nostdinc"]
    :ignore [:spatial :temporal]})

(compartment init
  {:sources ["init.c"]})

(firmware linux_rv64_init
  {:compartments [init]})
