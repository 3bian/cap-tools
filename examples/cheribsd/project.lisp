;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project cheribsd-cheriabi-hello
  {:target "rv64imacy"
    :output :elf
    :flags ["-std" "gnu11" "-ffreestanding" "-nostdinc"]
    :ignore [:spatial :temporal]})

(compartment app
  {:sources ["cheriabi_hello.c"]})

(firmware cheriabi_hello
  {:compartments [app]})
