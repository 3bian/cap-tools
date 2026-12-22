;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project javascript
  {:include ["../../cheriot-rtos.lisp"]})

(compartment hello {:sources ["{sdk}/../examples/09.javascript/hello.cc"]})

(firmware javascript
  {:libraries [microvium debug]
   :compartments [hello]
   :threads [{:name hello, :compartment hello, :entry say_hello, :priority 1, :stack-size 2048,
              :trusted-stack-frames 4}]})
