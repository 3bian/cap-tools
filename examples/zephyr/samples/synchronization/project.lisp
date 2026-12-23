;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project zephyr-synchronization
  {:include ["../../zephyr.lisp"]})

(compartment app
  {:sources ["{sdk}/samples/synchronization/src/main.c"]})

(firmware zephyr_synchronization
  {:compartments [app]
    :libraries [zephyr_core]})
