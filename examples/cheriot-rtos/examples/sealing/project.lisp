;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project sealing
  {:include ["../../cheriot-rtos.lisp"]})

(compartment identifier
  {:needs [cxxrt], :sources ["{sdk}/../examples/05.sealing/identifier.cc"]})

(compartment caller {:sources ["{sdk}/../examples/05.sealing/caller.cc"]})

(firmware sealing
  {:libraries [freestanding debug]
   :compartments [caller identifier]
   :threads [{:name caller, :compartment caller, :entry entry, :priority 1, :stack-size 1024,
              :trusted-stack-frames 3}]})
