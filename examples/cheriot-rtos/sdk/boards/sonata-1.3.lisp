;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(board sonata-1.3
  {:inherit sonata-1.1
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
                {:name Spi2Interrupt, :number 28, :priority 3}
                {:name GpioInterrupt, :number 4, :priority 3}]})
