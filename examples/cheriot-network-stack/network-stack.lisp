;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(compartment DNS
  {:include ["../../../git/network-stack/include"]
    :defines ["DEBUG_DNS=0" "CHERIOT_RTOS_OPTION_IPv6=false"]
    :sources ["../../../git/network-stack/lib/dns/dns.cc"
      "{sdk}/lib/unwind_error_handler/unwind.S"]})

(compartment Firewall
  {:include ["../../../git/network-stack/include"]
    :defines ["DEBUG_FIREWALL=0"
      "CHERIOT_RTOS_OPTION_IPv6=false"
      "CHERIOT_RTOS_OPTION_FORCE_NON_UNIQUE_MAC=false"]
    :sources ["../../../git/network-stack/lib/firewall/firewall.cc"]})

(compartment NetAPI
  {:needs [freestanding]
    :include ["../../../git/network-stack/include"]
    :defines ["DEBUG_NETAPI=0"
      "CHERIOT_NO_AMBIENT_MALLOC"
      "CHERIOT_RTOS_OPTION_IPv6=false"]
    :sources ["../../../git/network-stack/lib/netapi/NetAPI.cc"]})

(compartment TCPIP
  {:needs [freestanding string message_queue_library event_group cxxrt]
    :include ["../../../git/network-stack/include"
      "../../../git/network-stack/lib/tcpip"
      "../../../git/network-stack/third_party/freertos-plus-tcp/source/include"
      "../../../git/network-stack/third_party/freertos"
      "{sdk}/include"
      "{sdk}/include/FreeRTOS-Compat"]
    :defines ["DEBUG_TCPIP=0"
      "CHERIOT_CUSTOM_DEFAULT_MALLOC_CAPABILITY"
      "CHERIOT_EXPOSE_FREERTOS_SEMAPHORE"
      "NDEBUG"
      "CHERIOT_RTOS_OPTION_IPv6=false"
      "CHERIOT_RTOS_OPTION_NETWORK_INJECT_FAULTS=false"]
    :sources ["../../../git/network-stack/third_party/freertos/list.c"
      "../../../git/network-stack/lib/tcpip/externs.c"
      "../../../git/network-stack/lib/tcpip/FreeRTOS_IP_wrapper.c"
      "../../../git/network-stack/lib/tcpip/BufferManagement.cc"
      "../../../git/network-stack/lib/tcpip/driver_adaptor.cc"
      "../../../git/network-stack/lib/tcpip/network_wrapper.cc"
      "../../../git/network-stack/lib/tcpip/startup.cc"
      "../../../git/network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_BitConfig.c"
      "../../../git/network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_DNS.c"
      "../../../git/network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_DNS_Callback.c"
      "../../../git/network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_DNS_Networking.c"
      "../../../git/network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_DNS_Parser.c"
      "../../../git/network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_ICMP.c"
      "../../../git/network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_IP_Utils.c"
      "../../../git/network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_IPv4.c"
      "../../../git/network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_IPv4_Sockets.c"
      "../../../git/network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_IPv4_Utils.c"
      "../../../git/network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_ND.c"
      "../../../git/network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_RA.c"
      "../../../git/network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_Routing.c"
      "../../../git/network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_Sockets.c"
      "../../../git/network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_Stream_Buffer.c"
      "../../../git/network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_TCP_IP_IPv4.c"
      "../../../git/network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_TCP_Reception.c"
      "../../../git/network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_TCP_State_Handling.c"
      "../../../git/network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_TCP_State_Handling_IPv4.c"
      "../../../git/network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_TCP_Transmission.c"
      "../../../git/network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_TCP_Transmission_IPv4.c"
      "../../../git/network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_TCP_Utils.c"
      "../../../git/network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_TCP_Utils_IPv4.c"
      "../../../git/network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_Tiny_TCP.c"
      "../../../git/network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_UDP_IP.c"
      "../../../git/network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_UDP_IPv4.c"
      "{sdk}/lib/unwind_error_handler/unwind.S"]})

(library time_helpers
  {:needs [clock_helpers]
    :include ["../../../git/network-stack/include"]
    :sources ["../../../git/network-stack/lib/sntp/time-helpers.cc"]})

(compartment SNTP
  {:needs [freestanding]
    :shared-objects [{:name sntp_time_at_last_sync, :size 24}]
    :include ["../../../git/network-stack/lib/sntp"
      "../../../git/network-stack/include"
      "../../../git/network-stack/third_party/coreSNTP/source/include"
      "{sdk}/include"
      "{sdk}/include/FreeRTOS-Compat"]
    :defines ["DEBUG_SNTP=0"]
    :sources ["../../../git/network-stack/lib/sntp/sntp.cc"
      {:path "../../../git/network-stack/third_party/coreSNTP/source/core_sntp_client.c"
        :flags ["-DCHERIOT_CUSTOM_DEFAULT_MALLOC_CAPABILITY"]}
      {:path "../../../git/network-stack/third_party/coreSNTP/source/core_sntp_serializer.c"
        :flags ["-DCHERIOT_CUSTOM_DEFAULT_MALLOC_CAPABILITY"]}]})
