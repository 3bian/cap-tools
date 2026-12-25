;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project cheribsd-kernel
  {:include ["../cheribsd.lisp"]})

(compartment kernel
  {:sources ["../kernel_boot.S" "../kernel_main.c" "../virtio_net.c" "../fs_shell.c"]})

(firmware cheribsd_kernel
  {:compartments [kernel]
    :libraries [cheribsd_core]})
