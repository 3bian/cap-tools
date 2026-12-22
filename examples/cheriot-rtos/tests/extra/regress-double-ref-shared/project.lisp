;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project regress-double-reference-shared
  {:include ["../../../cheriot-rtos.lisp"]})

(compartment top
  {:shared-objects [{:name foo, :size 4}]
   :sources ["{sdk}/../tests.extra/regress-double_ref_shared/top1.cc"
             "{sdk}/../tests.extra/regress-double_ref_shared/top2.cc"]})

(firmware top_compartment
  {:libraries [freestanding debug]
   :compartments [top]
   :threads [{:name top, :compartment top, :entry entry, :priority 1, :stack-size 512,
              :trusted-stack-frames 1}]})
