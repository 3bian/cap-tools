;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project hardware-revoker-irqs
  {:board "../../../sdk/boards/ibex-safe-simulator.lisp"
   :include ["../../../cheriot-rtos.lisp"]})

(compartment top
  {:revocable-memory true, :sources ["{sdk}/../tests.extra/hardware_revoker_IRQs/top.cc"]})

(firmware top_compartment
  {:libraries [freestanding debug]
   :compartments [top]
   :threads [{:name top, :compartment top, :entry entry, :priority 1, :stack-size 1024,
              :trusted-stack-frames 1}]})
