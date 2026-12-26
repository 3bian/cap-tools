;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT
;; 512 KiB VirtIO-net CHERIoT board for the rust-net compartment demo.

(board sail-rust-net
  {:cpu "cheriot"
    :defines ["SAIL" "RISCV_HTIF" "ipconfigDRIVER_INCLUDED_RX_IP_CHECKSUM=0"
      "ipconfigDRIVER_INCLUDED_TX_IP_CHECKSUM=0"]
    :driver-include ["../../../cheriot-network-stack/include"
      "{sdk}/include/platform/sail"
      "{sdk}/include/platform/generic-riscv"]
    :revoker :software
    :revocable-start 0x80000000
    :clock 20000
    :tick-rate 10
    :simulation true
    :interrupts [{:name FakeInterrupt, :number 4, :priority 2}
      {:name EthernetInterrupt, :number 2, :priority 3}]
    :devices {:clint {:address 0x2000000, :size 0x10000}
      :plic {:address 0x0c000000, :size 0x400000}
      :shadow {:address 0x83000000, :size 0x4000}
      :uart {:address 0x10000000, :size 0x100}
      :ethernet {:address 0x10001000, :size 0x1000}}
    :memory {:ram {:origin 0x80000000, :size 0x80000}}
    :run {:options ["--core" "plain"
      "--device" "ethernet,at=0x10001000,interrupt=2,io=program:python3 examples/cap-riscv/net-bridge.py"]}})
