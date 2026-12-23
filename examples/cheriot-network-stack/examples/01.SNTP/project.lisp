;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(project sntp-example
  {:board "../../sail-net.lisp"
    :include-dirs ["../../include"
      "../../../../../git/network-stack/lib/sntp/include"]
    :include ["../../../cheriot-rtos/cheriot-rtos.lisp"
      "../../network-stack.lisp"]})

(compartment sntp_example
  {:needs [freestanding]
    :include ["../../../../../git/network-stack/include"]
    :defines ["CHERIOT_RTOS_OPTION_IPv6=false"]
    :sources ["../../../../../git/network-stack/examples/01.SNTP/sntp.cc"]})

(firmware sntp_example
  {:libraries [freestanding debug atomic8 time_helpers stdio]
    :compartments [randombytes wall_clock DNS TCPIP Firewall NetAPI SNTP sntp_example]
    :threads [{:name sntp_example, :compartment sntp_example, :entry example,
        :priority 1, :stack-size 3584, :trusted-stack-frames 6}
      {:name tcpip, :compartment TCPIP, :entry ip_thread_entry,
        :priority 1, :stack-size 3584, :trusted-stack-frames 5}
      {:name firewall, :compartment Firewall, :entry ethernet_run_driver,
        :priority 2, :stack-size 4096, :trusted-stack-frames 5}]})
