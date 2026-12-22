;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(board sonata-1.0
  {:inherit sonata-1.1
   :defines ["CHERIOT_NO_SAIL_83" "IBEX" "SONATA=10000" "SUNBURST"
             "ipconfigDRIVER_INCLUDED_RX_IP_CHECKSUM=1"
             "ipconfigDRIVER_INCLUDED_TX_IP_CHECKSUM=1" "STDERR_TO_STDOUT=1"]})
