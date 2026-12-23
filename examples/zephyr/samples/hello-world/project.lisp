;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project zephyr-hello-world
  {:include ["../../zephyr.lisp"]})

(compartment app
  {:sources ["{sdk}/samples/hello_world/src/main.c"]})

(firmware zephyr_hello_world
  {:compartments [app]
    :libraries [zephyr_core]})
