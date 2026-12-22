;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project memory-safety
  {:include ["../../cheriot-rtos.lisp"]})

(compartment memory_safety_inner
  {:sources ["{sdk}/../examples/08.memory_safety/memory_safety_inner.cc"]})

(compartment memory_safety_runner
  {:sources ["{sdk}/../examples/08.memory_safety/memory_safety_runner.cc"]})

(firmware memory_safety
  {:libraries [freestanding debug]
   :compartments [memory_safety_runner memory_safety_inner]
   :threads [{:name runner, :compartment memory_safety_runner, :entry entry, :priority 1,
              :stack-size 1024, :trusted-stack-frames 5}]})
