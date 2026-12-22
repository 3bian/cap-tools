;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project hello-compartment
  {:include ["../../cheriot-rtos.lisp"]})

(compartment uart {:sources ["{sdk}/../examples/02.hello_compartment/uart.cc"]})

(compartment hello {:sources ["{sdk}/../examples/02.hello_compartment/hello.cc"]})

(firmware hello_compartment
  {:libraries [freestanding debug]
   :compartments [hello uart]
   :threads [{:name hello, :compartment hello, :entry entry, :priority 1, :stack-size 512,
              :trusted-stack-frames 1}]})
