;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(board kudu-safe-simulator
  {:cpu "cheriot"
   :defines ["MICROSOFT_CHERIOT_SAFE" "RDCYCLE_OVERRIDE_CSR=mcycle"]
   :driver-include ["{sdk}/include/platform/kudu"
                    "{sdk}/include/platform/microsoft_cheriot_safe"
                    "{sdk}/include/platform/generic-riscv"]
   :revoker :software
   :clock 100000
   :tick-rate 10
   :simulation true
   :interrupts [{:name DummyInterrupt, :number 1, :priority 2, :edge-triggered true}]
   :devices {:clint {:address #x14001000, :size #x1000}
             :plic {:address #x10000000, :size #x400000}
             :uart {:address #x8f00b000, :size #x100}
             :shadow {:address #x200fe000, :size #x2000}}
   :memory {:ram {:origin #x20040000, :size #x40000}}})
