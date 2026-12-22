;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project hello-safe-compartment
  {:include ["../../cheriot-rtos.lisp"]})

(compartment uart {:sources ["{sdk}/../examples/03.hello_safe_compartment/uart.cc"]})

(compartment hello {:sources ["{sdk}/../examples/03.hello_safe_compartment/hello.cc"]})

(firmware hello_safe_compartment
  {:libraries [freestanding debug]
   :compartments [hello uart]
   :threads [{:name hello, :compartment hello, :entry entry, :priority 1, :stack-size 1024,
              :trusted-stack-frames 2}]})
