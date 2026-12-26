;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project freebsd-kernel
  {:include ["../freebsd.lisp"]})

(compartment kernel
  {:sources ["../kernel_boot.S" "../kernel_main.c"]})

(firmware freebsd_kernel
  {:compartments [kernel]
    :libraries [freebsd_core]})
