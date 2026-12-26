;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project cheri-linux-init
  {:target "rv64imacy"
    :output :elf
    :flags ["-std" "gnu11" "-ffreestanding" "-nostdinc"]
    :ignore [:spatial :temporal]})

(compartment init
  {:sources ["init_start.S" "init.c"]})

(firmware cheri_linux_init
  {:compartments [init]})
