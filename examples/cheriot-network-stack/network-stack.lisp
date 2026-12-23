;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(compartment DNS
  {:include ["{sdk}/../../network-stack/include"]
    :defines ["DEBUG_DNS=0" "CHERIOT_RTOS_OPTION_IPv6=false"]
    :sources ["{sdk}/../../network-stack/lib/dns/dns.cc"
      "{sdk}/lib/unwind_error_handler/unwind.S"]})

(compartment Firewall
  {:include ["{sdk}/../../network-stack/include"]
    :defines ["DEBUG_FIREWALL=0"
      "CHERIOT_RTOS_OPTION_IPv6=false"
      "CHERIOT_RTOS_OPTION_FORCE_NON_UNIQUE_MAC=false"]
    :sources ["{sdk}/../../network-stack/lib/firewall/firewall.cc"]})

(compartment NetAPI
  {:needs [freestanding]
    :include ["{sdk}/../../network-stack/include"]
    :defines ["DEBUG_NETAPI=0"
      "CHERIOT_NO_AMBIENT_MALLOC"
      "CHERIOT_RTOS_OPTION_IPv6=false"]
    :sources ["{sdk}/../../network-stack/lib/netapi/NetAPI.cc"]})

(compartment TCPIP
  {:needs [freestanding string message_queue_library event_group cxxrt]
    :include ["{sdk}/../../network-stack/include"
      "{sdk}/../../network-stack/lib/tcpip"
      "{sdk}/../../network-stack/third_party/freertos-plus-tcp/source/include"
      "{sdk}/../../network-stack/third_party/freertos"
      "{sdk}/include"
      "{sdk}/include/FreeRTOS-Compat"]
    :defines ["DEBUG_TCPIP=0"
      "CHERIOT_CUSTOM_DEFAULT_MALLOC_CAPABILITY"
      "CHERIOT_EXPOSE_FREERTOS_SEMAPHORE"
      "NDEBUG"
      "CHERIOT_RTOS_OPTION_IPv6=false"
      "CHERIOT_RTOS_OPTION_NETWORK_INJECT_FAULTS=false"]
    :sources ["{sdk}/../../network-stack/third_party/freertos/list.c"
      "{sdk}/../../network-stack/lib/tcpip/externs.c"
      "{sdk}/../../network-stack/lib/tcpip/FreeRTOS_IP_wrapper.c"
      "{sdk}/../../network-stack/lib/tcpip/BufferManagement.cc"
      "{sdk}/../../network-stack/lib/tcpip/driver_adaptor.cc"
      "{sdk}/../../network-stack/lib/tcpip/network_wrapper.cc"
      "{sdk}/../../network-stack/lib/tcpip/startup.cc"
      "{sdk}/../../network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_BitConfig.c"
      "{sdk}/../../network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_DNS.c"
      "{sdk}/../../network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_DNS_Callback.c"
      "{sdk}/../../network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_DNS_Networking.c"
      "{sdk}/../../network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_DNS_Parser.c"
      "{sdk}/../../network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_ICMP.c"
      "{sdk}/../../network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_IP_Utils.c"
      "{sdk}/../../network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_IPv4.c"
      "{sdk}/../../network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_IPv4_Sockets.c"
      "{sdk}/../../network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_IPv4_Utils.c"
      "{sdk}/../../network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_ND.c"
      "{sdk}/../../network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_RA.c"
      "{sdk}/../../network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_Routing.c"
      "{sdk}/../../network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_Sockets.c"
      "{sdk}/../../network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_Stream_Buffer.c"
      "{sdk}/../../network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_TCP_IP_IPv4.c"
      "{sdk}/../../network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_TCP_Reception.c"
      "{sdk}/../../network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_TCP_State_Handling.c"
      "{sdk}/../../network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_TCP_State_Handling_IPv4.c"
      "{sdk}/../../network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_TCP_Transmission.c"
      "{sdk}/../../network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_TCP_Transmission_IPv4.c"
      "{sdk}/../../network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_TCP_Utils.c"
      "{sdk}/../../network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_TCP_Utils_IPv4.c"
      "{sdk}/../../network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_Tiny_TCP.c"
      "{sdk}/../../network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_UDP_IP.c"
      "{sdk}/../../network-stack/third_party/freertos-plus-tcp/source/FreeRTOS_UDP_IPv4.c"
      "{sdk}/lib/unwind_error_handler/unwind.S"]})

(library time_helpers
  {:needs [clock_helpers]
    :include ["{sdk}/../../network-stack/include"]
    :sources ["{sdk}/../../network-stack/lib/sntp/time-helpers.cc"]})

(compartment SNTP
  {:needs [freestanding]
    :shared-objects [{:name sntp_time_at_last_sync, :size 24}]
    :include ["{sdk}/../../network-stack/lib/sntp"
      "{sdk}/../../network-stack/include"
      "{sdk}/../../network-stack/third_party/coreSNTP/source/include"
      "{sdk}/include"
      "{sdk}/include/FreeRTOS-Compat"]
    :defines ["DEBUG_SNTP=0"]
    :sources ["{sdk}/../../network-stack/lib/sntp/sntp.cc"
      {:path "{sdk}/../../network-stack/third_party/coreSNTP/source/core_sntp_client.c"
        :flags ["-DCHERIOT_CUSTOM_DEFAULT_MALLOC_CAPABILITY"]}
      {:path "{sdk}/../../network-stack/third_party/coreSNTP/source/core_sntp_serializer.c"
        :flags ["-DCHERIOT_CUSTOM_DEFAULT_MALLOC_CAPABILITY"]}]})
