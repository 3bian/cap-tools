;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project temporal-safety
  {:include ["../../cheriot-rtos.lisp"]})

(compartment allocate
  {:needs [freestanding debug], :sources ["{sdk}/../examples/04.temporal_safety/allocate.cc"]})

(compartment claimant
  {:needs [debug], :sources ["{sdk}/../examples/04.temporal_safety/claimant.cc"]})

(firmware temporal_safety
  {:compartments [allocate claimant]
   :threads [{:name allocate, :compartment allocate, :entry entry, :priority 1, :stack-size 1024,
              :trusted-stack-frames 4}]})
