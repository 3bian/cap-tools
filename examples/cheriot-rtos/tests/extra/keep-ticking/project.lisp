;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project keep-ticking
  {:board "../../../sdk/boards/ibex-safe-simulator.lisp"
   :include ["../../../cheriot-rtos.lisp"]})

(compartment top {:sources ["{sdk}/../tests.extra/keep_ticking/top.cc"]})

(firmware keep_ticking
  {:libraries [freestanding debug]
   :compartments [top]
   :threads [{:name entry1, :compartment top, :entry entry1, :priority 0, :stack-size 768,
              :trusted-stack-frames 1}
             {:name entry2, :compartment top, :entry entry2, :priority 0, :stack-size 768,
              :trusted-stack-frames 1}]})
