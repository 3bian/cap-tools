;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project hello-world
  {:include ["../../cheriot-rtos.lisp"]})

(compartment hello
  {:sources ["hello.cc"]})

(firmware hello_world
  {:libraries [freestanding debug]
   :compartments [hello]
   :threads [{:name hello, :compartment hello, :entry say_hello,
              :priority 1, :stack-size 512, :trusted-stack-frames 1}]})
