;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project producer-consumer
  {:mode :release
   :include ["../../cheriot-rtos.lisp" "components.lisp"]})

(firmware producer-consumer
  {:libraries [freestanding debug]
   :compartments [producer consumer message_queue]
   :threads [{:name producer-main, :compartment producer, :entry run, :priority 1,
              :stack-size 1280, :trusted-stack-frames 5}
             {:name consumer-main, :compartment consumer, :entry run, :priority 1,
              :stack-size 1280, :trusted-stack-frames 3}]})
