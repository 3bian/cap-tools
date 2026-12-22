;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project compartmentalisation
  {:board "../../sdk/boards/ibex-safe-simulator.lisp"
   :include ["../../cheriot-rtos.lisp"]})

(compartment js
  {:sources [{:path "{sdk}/../exercises/01.compartmentalisation/js.cc"
              :flags ["-O0"]
              :force-include ["{sdk}/include/allocator.h"]}
             "{sdk}/../exercises/01.compartmentalisation/secret.cc"]})

(firmware javascript
  {:libraries [crt freestanding string microvium atomic_fixed debug]
   :compartments [js]
   :threads [{:name js, :compartment js, :entry run, :priority 1, :stack-size 2048,
              :trusted-stack-frames 4}]})
