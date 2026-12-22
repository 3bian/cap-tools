;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project error-handling
  {:include ["../../cheriot-rtos.lisp"]})

(compartment uart {:sources ["{sdk}/../examples/07.error_handling/uart.cc"]})

(compartment hello {:sources ["{sdk}/../examples/07.error_handling/hello.cc"]})

(firmware error_handling
  {:libraries [freestanding debug]
   :compartments [hello uart]
   :threads [{:name hello, :compartment hello, :entry entry, :priority 1, :stack-size 1024,
              :trusted-stack-frames 2}]})
