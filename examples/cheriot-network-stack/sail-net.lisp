;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(board sail-net
  {:cpu "cheriot"
    :defines ["SAIL" "RISCV_HTIF" "ipconfigDRIVER_INCLUDED_RX_IP_CHECKSUM=1"
      "ipconfigDRIVER_INCLUDED_TX_IP_CHECKSUM=1"]
    :driver-include ["{sdk}/include/platform/sail"
      "{sdk}/include/platform/generic-riscv"
      "{sdk}/include/platform/sunburst"]
    :revoker :software
    :revocable-start 0x80000000
    :clock 20000
    :tick-rate 10
    :simulation true
    :interrupts [{:name FakeInterrupt, :number 4, :priority 2}
      {:name EthernetInterrupt, :number 2, :priority 3}
      {:name SpiEthmacInterrupt, :number 25, :priority 3}]
    :devices {:clint {:address 0x2000000, :size 0x10000}
      :shadow {:address 0x83000000, :size 0x4000}
      :uart {:address 0x10000000, :size 0x100}
      :spi_ethmac {:address 0x10001000, :size 0x1000}
      :gpio_board {:address 0x10002000, :size 0x1c}}
    :memory {:ram {:origin 0x80000000, :size 0xa0000}}
    :run {:options ["--core" "plain"]}})
