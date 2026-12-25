// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#ifndef CHERIBSD_VIRTIO_NET_H
#define CHERIBSD_VIRTIO_NET_H

#include <sys/types.h>

struct vtnet_config {
    int ready;
    int dhcp_ok;
    uint64_t mmio_base;
    uint8_t mac[6];
    uint8_t ip[4];
    uint8_t mask[4];
    uint8_t gw[4];
    uint8_t dns[4];
    uint64_t tx_packets;
    uint64_t rx_packets;
};

int vtnet_init(const void *root_cap, uint64_t mmio_base);
const struct vtnet_config *vtnet_info(void);
int vtnet_dhcp(void);
int vtnet_ping(const uint8_t ip[4], int count);
int vtnet_dns_query(const char *hostname, uint8_t out_ip[4]);
int vtnet_http_get(const uint8_t ip[4], uint16_t port, const char *host, const char *path);
int vtnet_parse_ipv4(const char *s, uint8_t out[4]);
void vtnet_print_status(void);

#endif
