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
    :devices {:clint {:address 0x14001000, :size 0x1000}
      :plic {:address 0x10000000, :size 0x400000}
      :uart {:address 0x8f00b000, :size 0x100}
      :shadow {:address 0x200fe000, :size 0x2000}}
    :memory {:ram {:origin 0x20040000, :size 0x40000}}})
