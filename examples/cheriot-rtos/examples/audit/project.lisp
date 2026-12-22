;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project audit
  {:include ["../../cheriot-rtos.lisp"]})

(compartment caesar {:sources ["{sdk}/../examples/10.audit/caesar_cypher.cc"]})

(compartment entry {:sources ["{sdk}/../examples/10.audit/entry.cc"]})

(compartment producer {:sources ["{sdk}/../examples/10.audit/producer.cc"]})

(compartment consumer {:sources ["{sdk}/../examples/10.audit/consumer.cc"]})

(firmware audit
  {:libraries [freestanding debug string]
   :compartments [entry caesar producer consumer]
   :threads [{:name entry, :compartment entry, :entry entry, :priority 1, :stack-size 1024,
              :trusted-stack-frames 3}]})
