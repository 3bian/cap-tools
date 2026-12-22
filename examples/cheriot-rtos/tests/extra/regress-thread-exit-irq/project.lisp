;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project regress-thread-exit-irq
  {:include ["../../../cheriot-rtos.lisp"]})

(compartment helper {:sources ["{sdk}/../tests.extra/regress-thread_exit_IRQ/helper.cc"]})

(compartment top {:sources ["{sdk}/../tests.extra/regress-thread_exit_IRQ/top.cc"]})

(firmware top_compartment
  {:libraries [freestanding debug]
   :compartments [top helper]
   :threads [{:name top, :compartment top, :entry entry, :priority 1, :stack-size 512,
              :trusted-stack-frames 1}]})
