;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(board sonata-1.1
  {:cpu "cheriot-ibex"
   :defines ["IBEX" "SONATA=10100" "SUNBURST" "ipconfigDRIVER_INCLUDED_RX_IP_CHECKSUM=1"
             "ipconfigDRIVER_INCLUDED_TX_IP_CHECKSUM=1" "STDERR_TO_STDOUT=1"]
   :driver-include ["{sdk}/include/platform/sunburst" "{sdk}/include/platform/ibex"
                    "{sdk}/include/platform/generic-riscv"]
   :revoker :hardware
   :clock 40000000
   :tick-rate 100
   :simulation false
   :revocable-start #x100000
   :interrupts [{:name RevokerInterrupt, :number 1, :priority 2, :edge-triggered true}
                {:name EthernetInterrupt, :number 2, :priority 3}
                {:name UsbDevInterrupt, :number 3, :priority 3}
                {:name Uart0Interrupt, :number 8, :priority 3}
                {:name Uart1Interrupt, :number 9, :priority 3}
                {:name Uart2Interrupt, :number 10, :priority 3}
                {:name I2c0Interrupt, :number 16, :priority 3}
                {:name I2c1Interrupt, :number 17, :priority 3}
                {:name SpiLcdInterrupt, :number 24, :priority 3}
                {:name SpiEthmacInterrupt, :number 25, :priority 3}
                {:name Spi0Interrupt, :number 26, :priority 3}
                {:name Spi1Interrupt, :number 27, :priority 3}
                {:name Spi2Interrupt, :number 28, :priority 3}]
   :devices {:shadow {:address #x30000000, :size #x800}
             :gpio_board {:address #x80000000, :size #x1c}
             :gpio_rpi {:address #x80000040, :size #x1c}
             :gpio_arduino {:address #x80000080, :size #x1c}
             :gpio_pmod0 {:address #x800000c0, :size #x1c}
             :gpio_pmod1 {:address #x80000100, :size #x1c}
             :gpio_pmodc {:address #x80000140, :size #x1c}
             :pwm {:address #x80001000, :size #x30}
             :pwm_lcd {:address #x80001030, :size #x8}
             :pinmux_pins_sinks {:address #x80005000, :size #x55}
             :pinmux_block_sinks {:address #x80005800, :size #x46}
             :rgbled {:address #x80009000, :size #x20}
             :revoker {:address #x8000a000, :size #x1000}
             :adc {:address #x8000b000, :size #x1000}
             :clint {:address #x80040000, :size #x10000}
             :uart {:address #x80100000, :size #x34}
             :uart1 {:address #x80101000, :size #x34}
             :uart2 {:address #x80102000, :size #x34}
             :i2c0 {:address #x80200000, :size #x80}
             :i2c1 {:address #x80201000, :size #x80}
             :spi_lcd {:address #x80300000, :size #x1000}
             :spi_ethmac {:address #x80301000, :size #x1000}
             :spi0 {:address #x80302000, :size #x1000}
             :spi1 {:address #x80303000, :size #x1000}
             :spi2 {:address #x80304000, :size #x1000}
             :usbdev {:address #x80400000, :size #x1000}
             :plic {:address #x88000000, :size #x400000}}
   :memory {:code {:origin #x40000000, :size #x100000}, :data {:origin #x101000, :size #x1f000}}})
