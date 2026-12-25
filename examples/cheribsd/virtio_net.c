// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#include <sys/types.h>
#include <sys/systm.h>
#include <sys/libkern.h>

#include "virtio_net.h"

/* VirtIO v1.0 MMIO register offsets */
#define VIRTIO_MMIO_MAGIC             0x000U
#define VIRTIO_MMIO_VERSION           0x004U
#define VIRTIO_MMIO_DEVICE_ID         0x008U
#define VIRTIO_MMIO_DEVICE_FEATURES   0x010U
#define VIRTIO_MMIO_DEVICE_FEAT_SEL   0x014U
#define VIRTIO_MMIO_DRIVER_FEATURES   0x020U
#define VIRTIO_MMIO_DRIVER_FEAT_SEL   0x024U
#define VIRTIO_MMIO_QUEUE_SEL         0x030U
#define VIRTIO_MMIO_QUEUE_NUM_MAX     0x034U
#define VIRTIO_MMIO_QUEUE_NUM         0x038U
#define VIRTIO_MMIO_QUEUE_READY       0x044U
#define VIRTIO_MMIO_QUEUE_NOTIFY      0x050U
#define VIRTIO_MMIO_INT_STATUS        0x060U
#define VIRTIO_MMIO_INT_ACK           0x064U
#define VIRTIO_MMIO_STATUS            0x070U
#define VIRTIO_MMIO_QUEUE_DESC_LOW    0x080U
#define VIRTIO_MMIO_QUEUE_DESC_HIGH   0x084U
#define VIRTIO_MMIO_QUEUE_AVAIL_LOW   0x090U
#define VIRTIO_MMIO_QUEUE_AVAIL_HIGH  0x094U
#define VIRTIO_MMIO_QUEUE_USED_LOW    0x0a0U
#define VIRTIO_MMIO_QUEUE_USED_HIGH   0x0a4U
#define VIRTIO_MMIO_CONFIG            0x100U

#define VIRTIO_MAGIC_VALUE            0x74726976U
#define VIRTIO_STATUS_ACK             1U
#define VIRTIO_STATUS_DRIVER          2U
#define VIRTIO_STATUS_DRIVER_OK       4U
#define VIRTIO_STATUS_FEATURES_OK     8U

#define VIRTQ_DESC_F_WRITE            2U
#define VQ_SIZE                       16U
#define VNET_HDR_LEN                  12U
#define FRAME_BUF_SIZE                1600U

#define ETH_P_IP                      0x0800U
#define ETH_P_ARP                     0x0806U
#define IP_PROTO_ICMP                 1U
#define IP_PROTO_TCP                  6U
#define IP_PROTO_UDP                  17U

struct virtq_desc {
    uint64_t addr;
    uint32_t len;
    uint16_t flags;
    uint16_t next;
};

struct virtq_avail {
    uint16_t flags;
    uint16_t idx;
    uint16_t ring[VQ_SIZE];
    uint16_t used_event;
};

struct virtq_used_elem {
    uint32_t id;
    uint32_t len;
};

struct virtq_used {
    uint16_t flags;
    uint16_t idx;
    struct virtq_used_elem ring[VQ_SIZE];
    uint16_t avail_event;
};

static volatile uint8_t *vtnet_mmio;
static struct vtnet_config vtnet_cfg;

static struct virtq_desc rx_desc[VQ_SIZE] __attribute__((__aligned__(4096)));
static struct virtq_avail rx_avail __attribute__((__aligned__(4096)));
static struct virtq_used rx_used __attribute__((__aligned__(4096)));
static uint8_t rx_bufs[VQ_SIZE][FRAME_BUF_SIZE] __attribute__((__aligned__(64)));
static uint16_t rx_last_used;

static struct virtq_desc tx_desc[VQ_SIZE] __attribute__((__aligned__(4096)));
static struct virtq_avail tx_avail __attribute__((__aligned__(4096)));
static struct virtq_used tx_used __attribute__((__aligned__(4096)));
static uint8_t tx_buf[FRAME_BUF_SIZE] __attribute__((__aligned__(64)));
static uint16_t tx_last_used;

static uint8_t gw_mac[6];
static int gw_mac_valid;
static uint16_t ip_ident = 1;

static void vtnet_mb(void)
{
    __asm__ volatile("fence iorw, iorw" ::: "memory");
}

static uint64_t read_time(void)
{
    uint64_t t;
    __asm__ volatile("csrr %0, time" : "=r"(t));
    return t;
}

static uint32_t mmio_r32(uint32_t off)
{
    volatile uint32_t *p = (volatile uint32_t *)(vtnet_mmio + off);
    return *p;
}

static void mmio_w32(uint32_t off, uint32_t val)
{
    volatile uint32_t *p = (volatile uint32_t *)(vtnet_mmio + off);
    *p = val;
    vtnet_mb();
}

static uint8_t mmio_r8(uint32_t off)
{
    return vtnet_mmio[off];
}

static uint64_t phys_of(const void *p)
{
    return (uint64_t)__builtin_cheri_address_get((void *)p);
}

static uint16_t rd16be(const uint8_t *p)
{
    return (uint16_t)(((uint16_t)p[0] << 8) | p[1]);
}

static uint32_t rd32be(const uint8_t *p)
{
    return ((uint32_t)p[0] << 24)
         | ((uint32_t)p[1] << 16)
         | ((uint32_t)p[2] << 8)
         | (uint32_t)p[3];
}

static void wr16be(uint8_t *p, uint16_t v)
{
    p[0] = (uint8_t)(v >> 8);
    p[1] = (uint8_t)(v & 0xffU);
}

static void wr32be(uint8_t *p, uint32_t v)
{
    p[0] = (uint8_t)(v >> 24);
    p[1] = (uint8_t)((v >> 16) & 0xffU);
    p[2] = (uint8_t)((v >> 8) & 0xffU);
    p[3] = (uint8_t)(v & 0xffU);
}

static uint16_t cksum16(const uint8_t *data, size_t len)
{
    uint32_t sum = 0;
    size_t i = 0;
    while (i + 1 < len) {
        sum += ((uint32_t)data[i] << 8) | data[i + 1];
        i += 2;
    }
    if (i < len) {
        sum += (uint32_t)data[i] << 8;
    }
    while (sum >> 16) {
        sum = (sum & 0xffffU) + (sum >> 16);
    }
    return (uint16_t)(~sum & 0xffffU);
}

static uint16_t l4_cksum(const uint8_t src[4], const uint8_t dst[4],
                         uint8_t proto, const uint8_t *data, size_t len)
{
    uint32_t sum = 0;
    sum += ((uint32_t)src[0] << 8) | src[1];
    sum += ((uint32_t)src[2] << 8) | src[3];
    sum += ((uint32_t)dst[0] << 8) | dst[1];
    sum += ((uint32_t)dst[2] << 8) | dst[3];
    sum += (uint32_t)proto;
    sum += (uint32_t)len;
    size_t i = 0;
    while (i + 1 < len) {
        sum += ((uint32_t)data[i] << 8) | data[i + 1];
        i += 2;
    }
    if (i < len) {
        sum += (uint32_t)data[i] << 8;
    }
    while (sum >> 16) {
        sum = (sum & 0xffffU) + (sum >> 16);
    }
    return (uint16_t)(~sum & 0xffffU);
}

static void setup_queue(uint32_t qidx, struct virtq_desc *d,
                        struct virtq_avail *a, struct virtq_used *u)
{
    mmio_w32(VIRTIO_MMIO_QUEUE_SEL, qidx);
    mmio_w32(VIRTIO_MMIO_QUEUE_NUM, VQ_SIZE);
    uint64_t da = phys_of(d);
    uint64_t aa = phys_of(a);
    uint64_t ua = phys_of(u);
    mmio_w32(VIRTIO_MMIO_QUEUE_DESC_LOW, (uint32_t)(da & 0xffffffffU));
    mmio_w32(VIRTIO_MMIO_QUEUE_DESC_HIGH, (uint32_t)(da >> 32));
    mmio_w32(VIRTIO_MMIO_QUEUE_AVAIL_LOW, (uint32_t)(aa & 0xffffffffU));
    mmio_w32(VIRTIO_MMIO_QUEUE_AVAIL_HIGH, (uint32_t)(aa >> 32));
    mmio_w32(VIRTIO_MMIO_QUEUE_USED_LOW, (uint32_t)(ua & 0xffffffffU));
    mmio_w32(VIRTIO_MMIO_QUEUE_USED_HIGH, (uint32_t)(ua >> 32));
    mmio_w32(VIRTIO_MMIO_QUEUE_READY, 1U);
}

int vtnet_init(const void *root_cap, uint64_t mmio_base)
{
    memset(&vtnet_cfg, 0, sizeof(vtnet_cfg));
    vtnet_cfg.mmio_base = mmio_base;

    void *cap = __builtin_cheri_address_set((void *)root_cap, (size_t)mmio_base);
    cap = __builtin_cheri_bounds_set(cap, 0x1000U);
    vtnet_mmio = (volatile uint8_t *)cap;

    uint32_t magic = mmio_r32(VIRTIO_MMIO_MAGIC);
    uint32_t version = mmio_r32(VIRTIO_MMIO_VERSION);
    uint32_t dev_id = mmio_r32(VIRTIO_MMIO_DEVICE_ID);
    if (magic != VIRTIO_MAGIC_VALUE || version != 2U || dev_id != 1U) {
        return -1;
    }

    mmio_w32(VIRTIO_MMIO_STATUS, 0U);
    mmio_w32(VIRTIO_MMIO_STATUS, VIRTIO_STATUS_ACK | VIRTIO_STATUS_DRIVER);

    mmio_w32(VIRTIO_MMIO_DEVICE_FEAT_SEL, 0U);
    uint32_t f0 = mmio_r32(VIRTIO_MMIO_DEVICE_FEATURES);
    mmio_w32(VIRTIO_MMIO_DEVICE_FEAT_SEL, 1U);
    uint32_t f1 = mmio_r32(VIRTIO_MMIO_DEVICE_FEATURES);

    mmio_w32(VIRTIO_MMIO_DRIVER_FEAT_SEL, 0U);
    mmio_w32(VIRTIO_MMIO_DRIVER_FEATURES, f0 & (1U << 5));
    mmio_w32(VIRTIO_MMIO_DRIVER_FEAT_SEL, 1U);
    mmio_w32(VIRTIO_MMIO_DRIVER_FEATURES, f1 & 1U);

    mmio_w32(VIRTIO_MMIO_STATUS,
             VIRTIO_STATUS_ACK | VIRTIO_STATUS_DRIVER | VIRTIO_STATUS_FEATURES_OK);
    if ((mmio_r32(VIRTIO_MMIO_STATUS) & VIRTIO_STATUS_FEATURES_OK) == 0U) {
        return -2;
    }

    for (uint32_t i = 0; i < 6U; i++) {
        vtnet_cfg.mac[i] = mmio_r8(VIRTIO_MMIO_CONFIG + i);
    }

    memset(rx_desc, 0, sizeof(rx_desc));
    memset(&rx_avail, 0, sizeof(rx_avail));
    memset(&rx_used, 0, sizeof(rx_used));
    memset(tx_desc, 0, sizeof(tx_desc));
    memset(&tx_avail, 0, sizeof(tx_avail));
    memset(&tx_used, 0, sizeof(tx_used));
    rx_last_used = 0;
    tx_last_used = 0;
    gw_mac_valid = 0;

    setup_queue(0U, rx_desc, &rx_avail, &rx_used);
    setup_queue(1U, tx_desc, &tx_avail, &tx_used);

    for (uint16_t i = 0; i < VQ_SIZE; i++) {
        rx_desc[i].addr = phys_of(rx_bufs[i]);
        rx_desc[i].len = FRAME_BUF_SIZE;
        rx_desc[i].flags = VIRTQ_DESC_F_WRITE;
        rx_desc[i].next = 0;
        rx_avail.ring[i] = i;
    }
    vtnet_mb();
    rx_avail.idx = VQ_SIZE;
    vtnet_mb();

    mmio_w32(VIRTIO_MMIO_STATUS,
             VIRTIO_STATUS_ACK | VIRTIO_STATUS_DRIVER | VIRTIO_STATUS_FEATURES_OK | VIRTIO_STATUS_DRIVER_OK);
    mmio_w32(VIRTIO_MMIO_QUEUE_NOTIFY, 0U);

    vtnet_cfg.ready = 1;
    return 0;
}

const struct vtnet_config *vtnet_info(void)
{
    return &vtnet_cfg;
}

static int vtnet_send_frame(const uint8_t *frame, size_t len)
{
    if (!vtnet_cfg.ready || len + VNET_HDR_LEN > FRAME_BUF_SIZE) {
        return -1;
    }
    memset(tx_buf, 0, VNET_HDR_LEN);
    memcpy(tx_buf + VNET_HDR_LEN, frame, len);
    vtnet_mb();

    uint16_t idx = tx_avail.idx;
    uint16_t slot = idx % VQ_SIZE;
    tx_desc[slot].addr = phys_of(tx_buf);
    tx_desc[slot].len = (uint32_t)(VNET_HDR_LEN + len);
    tx_desc[slot].flags = 0;
    tx_desc[slot].next = 0;
    tx_avail.ring[slot] = slot;
    vtnet_mb();
    tx_avail.idx = (uint16_t)(idx + 1U);
    vtnet_mb();
    mmio_w32(VIRTIO_MMIO_QUEUE_NOTIFY, 1U);

    uint64_t deadline = read_time() + 5000000ULL;
    while (*(volatile uint16_t *)&tx_used.idx == tx_last_used) {
        if (read_time() > deadline) {
            return -2;
        }
        vtnet_mb();
    }
    tx_last_used = *(volatile uint16_t *)&tx_used.idx;
    uint32_t ist = mmio_r32(VIRTIO_MMIO_INT_STATUS);
    if (ist != 0U) {
        mmio_w32(VIRTIO_MMIO_INT_ACK, ist);
    }
    vtnet_cfg.tx_packets++;
    return 0;
}

static int vtnet_recv_frame(uint8_t *out, size_t max_len, uint64_t timeout_ticks)
{
    uint64_t deadline = read_time() + timeout_ticks;
    for (;;) {
        vtnet_mb();
        uint16_t uidx = *(volatile uint16_t *)&rx_used.idx;
        if (uidx != rx_last_used) {
            uint16_t slot = rx_last_used % VQ_SIZE;
            uint32_t id = rx_used.ring[slot].id;
            uint32_t total = rx_used.ring[slot].len;
            rx_last_used++;

            int flen = 0;
            if (id < VQ_SIZE && total > VNET_HDR_LEN) {
                size_t avail = total - VNET_HDR_LEN;
                if (avail > max_len) {
                    avail = max_len;
                }
                memcpy(out, rx_bufs[id] + VNET_HDR_LEN, avail);
                flen = (int)avail;
                vtnet_cfg.rx_packets++;
            }

            if (id < VQ_SIZE) {
                rx_desc[id].addr = phys_of(rx_bufs[id]);
                rx_desc[id].len = FRAME_BUF_SIZE;
                rx_desc[id].flags = VIRTQ_DESC_F_WRITE;
                rx_desc[id].next = 0;
                uint16_t aidx = rx_avail.idx;
                rx_avail.ring[aidx % VQ_SIZE] = (uint16_t)id;
                vtnet_mb();
                rx_avail.idx = (uint16_t)(aidx + 1U);
                vtnet_mb();
                mmio_w32(VIRTIO_MMIO_QUEUE_NOTIFY, 0U);
            }

            uint32_t ist = mmio_r32(VIRTIO_MMIO_INT_STATUS);
            if (ist != 0U) {
                mmio_w32(VIRTIO_MMIO_INT_ACK, ist);
            }
            if (flen > 0) {
                return flen;
            }
        }
        if (read_time() > deadline) {
            return 0;
        }
    }
}

static void build_ipv4_hdr(uint8_t *ip, uint8_t proto, uint16_t payload_len,
                           const uint8_t src[4], const uint8_t dst[4])
{
    memset(ip, 0, 20);
    ip[0] = 0x45U;
    wr16be(ip + 2, (uint16_t)(20U + payload_len));
    wr16be(ip + 4, ip_ident++);
    ip[8] = 64U;
    ip[9] = proto;
    memcpy(ip + 12, src, 4);
    memcpy(ip + 16, dst, 4);
    wr16be(ip + 10, cksum16(ip, 20));
}

static int vtnet_send_dhcp(uint8_t msg_type, uint32_t xid,
                           const uint8_t req_ip[4], const uint8_t srv_ip[4])
{
    static uint8_t pkt[600];
    memset(pkt, 0, sizeof(pkt));
    memset(pkt, 0xff, 6);
    memcpy(pkt + 6, vtnet_cfg.mac, 6);
    wr16be(pkt + 12, ETH_P_IP);

    uint8_t *udp = pkt + 14 + 20;
    uint8_t *bootp = udp + 8;
    bootp[0] = 1U; /* BOOTREQUEST */
    bootp[1] = 1U; /* Ethernet */
    bootp[2] = 6U; /* HLEN */
    wr32be(bootp + 4, xid);
    wr16be(bootp + 10, 0x8000U); /* broadcast */
    memcpy(bootp + 28, vtnet_cfg.mac, 6);
    bootp[236] = 0x63U;
    bootp[237] = 0x82U;
    bootp[238] = 0x53U;
    bootp[239] = 0x63U;

    size_t o = 240;
    bootp[o++] = 53U; bootp[o++] = 1U; bootp[o++] = msg_type;
    if (msg_type == 3U && req_ip != NULL) {
        bootp[o++] = 50U; bootp[o++] = 4U;
        memcpy(bootp + o, req_ip, 4); o += 4;
        if (srv_ip != NULL) {
            bootp[o++] = 54U; bootp[o++] = 4U;
            memcpy(bootp + o, srv_ip, 4); o += 4;
        }
    }
    bootp[o++] = 55U; bootp[o++] = 3U; bootp[o++] = 1U; bootp[o++] = 3U; bootp[o++] = 6U;
    bootp[o++] = 255U;
    if (o < 300U) {
        o = 300U;
    }

    uint16_t udp_len = (uint16_t)(8U + o);
    wr16be(udp + 0, 68U);
    wr16be(udp + 2, 67U);
    wr16be(udp + 4, udp_len);
    wr16be(udp + 6, 0U);

    uint8_t zero_ip[4] = {0, 0, 0, 0};
    uint8_t bcast_ip[4] = {255, 255, 255, 255};
    build_ipv4_hdr(pkt + 14, IP_PROTO_UDP, udp_len, zero_ip, bcast_ip);

    return vtnet_send_frame(pkt, 14U + 20U + udp_len);
}

int vtnet_dhcp(void)
{
    if (!vtnet_cfg.ready) {
        return -1;
    }
    static uint8_t rx[FRAME_BUF_SIZE];
    uint32_t xid = 0x43425344U; /* "CBSD" */
    uint8_t offered_ip[4] = {0, 0, 0, 0};
    uint8_t server_ip[4] = {0, 0, 0, 0};
    int got_offer = 0;

    for (int attempt = 0; attempt < 3 && !got_offer; attempt++) {
        if (vtnet_send_dhcp(1U, xid, NULL, NULL) != 0) {
            return -2;
        }
        uint64_t end = read_time() + 15000000ULL;
        while (read_time() < end) {
            int n = vtnet_recv_frame(rx, sizeof(rx), 2000000ULL);
            if (n < 14 + 20 + 8 + 244) {
                continue;
            }
            if (rd16be(rx + 12) != ETH_P_IP || rx[14 + 9] != IP_PROTO_UDP) {
                continue;
            }
            uint8_t *udp = rx + 14 + 20;
            if (rd16be(udp + 0) != 67U || rd16be(udp + 2) != 68U) {
                continue;
            }
            uint8_t *bp = udp + 8;
            if (bp[0] != 2U || rd32be(bp + 4) != xid) {
                continue;
            }
            memcpy(offered_ip, bp + 16, 4);
            memcpy(server_ip, bp + 20, 4);
            memcpy(gw_mac, rx + 6, 6);
            gw_mac_valid = 1;
            got_offer = 1;
            break;
        }
    }
    if (!got_offer) {
        return -3;
    }

    if (vtnet_send_dhcp(3U, xid, offered_ip, server_ip) != 0) {
        return -4;
    }
    uint64_t end = read_time() + 15000000ULL;
    while (read_time() < end) {
        int n = vtnet_recv_frame(rx, sizeof(rx), 2000000ULL);
        if (n < 14 + 20 + 8 + 244) {
            continue;
        }
        if (rd16be(rx + 12) != ETH_P_IP || rx[14 + 9] != IP_PROTO_UDP) {
            continue;
        }
        uint8_t *udp = rx + 14 + 20;
        if (rd16be(udp + 0) != 67U || rd16be(udp + 2) != 68U) {
            continue;
        }
        uint8_t *bp = udp + 8;
        if (bp[0] != 2U || rd32be(bp + 4) != xid) {
            continue;
        }
        memcpy(vtnet_cfg.ip, bp + 16, 4);
        vtnet_cfg.mask[0] = 255; vtnet_cfg.mask[1] = 255; vtnet_cfg.mask[2] = 255; vtnet_cfg.mask[3] = 0;
        memcpy(vtnet_cfg.gw, server_ip, 4);
        memcpy(vtnet_cfg.dns, server_ip, 4);

        size_t o = 240;
        size_t bplen = (size_t)(n - (14 + 20 + 8));
        while (o < bplen) {
            uint8_t code = bp[o++];
            if (code == 255U) {
                break;
            }
            if (code == 0U) {
                continue;
            }
            if (o >= bplen) {
                break;
            }
            uint8_t olen = bp[o++];
            if (o + olen > bplen) {
                break;
            }
            if (code == 1U && olen >= 4U) {
                memcpy(vtnet_cfg.mask, bp + o, 4);
            } else if (code == 3U && olen >= 4U) {
                memcpy(vtnet_cfg.gw, bp + o, 4);
            } else if (code == 6U && olen >= 4U) {
                memcpy(vtnet_cfg.dns, bp + o, 4);
            }
            o += olen;
        }
        vtnet_cfg.dhcp_ok = 1;
        return 0;
    }
    return -5;
}

static int vtnet_arp_resolve(const uint8_t target_ip[4], uint8_t mac_out[6])
{
    if (gw_mac_valid && memcmp(target_ip, vtnet_cfg.gw, 4) == 0) {
        memcpy(mac_out, gw_mac, 6);
        return 0;
    }
    uint8_t pkt[42];
    memset(pkt, 0, sizeof(pkt));
    memset(pkt, 0xff, 6);
    memcpy(pkt + 6, vtnet_cfg.mac, 6);
    wr16be(pkt + 12, ETH_P_ARP);
    uint8_t *arp = pkt + 14;
    wr16be(arp + 0, 1U);
    wr16be(arp + 2, ETH_P_IP);
    arp[4] = 6U;
    arp[5] = 4U;
    wr16be(arp + 6, 1U); /* ARP request */
    memcpy(arp + 8, vtnet_cfg.mac, 6);
    memcpy(arp + 14, vtnet_cfg.ip, 4);
    memcpy(arp + 24, target_ip, 4);

    if (vtnet_send_frame(pkt, sizeof(pkt)) != 0) {
        return -1;
    }
    static uint8_t rx[FRAME_BUF_SIZE];
    uint64_t end = read_time() + 10000000ULL;
    while (read_time() < end) {
        int n = vtnet_recv_frame(rx, sizeof(rx), 2000000ULL);
        if (n >= 42 && rd16be(rx + 12) == ETH_P_ARP && rd16be(rx + 20) == 2U) {
            if (memcmp(rx + 28, target_ip, 4) == 0) {
                memcpy(mac_out, rx + 22, 6);
                if (memcmp(target_ip, vtnet_cfg.gw, 4) == 0) {
                    memcpy(gw_mac, rx + 22, 6);
                    gw_mac_valid = 1;
                }
                return 0;
            }
        }
    }
    return -2;
}

int vtnet_ping(const uint8_t ip[4], int count)
{
    if (!vtnet_cfg.ready || !vtnet_cfg.dhcp_ok) {
        printf("ping: vtnet0 not configured\n");
        return -1;
    }
    uint8_t dst_mac[6];
    const uint8_t *next_hop = vtnet_cfg.gw;
    if (vtnet_arp_resolve(next_hop, dst_mac) != 0) {
        printf("ping: ARP resolution failed for %u.%u.%u.%u\n",
               next_hop[0], next_hop[1], next_hop[2], next_hop[3]);
        return -2;
    }

    printf("PING %u.%u.%u.%u: 32 data bytes\n", ip[0], ip[1], ip[2], ip[3]);
    int ok = 0;
    static uint8_t rx[FRAME_BUF_SIZE];
    for (int seq = 1; seq <= count; seq++) {
        uint8_t pkt[14 + 20 + 8 + 32];
        memset(pkt, 0, sizeof(pkt));
        memcpy(pkt + 0, dst_mac, 6);
        memcpy(pkt + 6, vtnet_cfg.mac, 6);
        wr16be(pkt + 12, ETH_P_IP);

        uint8_t *icmp = pkt + 14 + 20;
        icmp[0] = 8U; /* echo request */
        icmp[1] = 0U;
        wr16be(icmp + 4, 0x4253U);
        wr16be(icmp + 6, (uint16_t)seq);
        for (int k = 0; k < 32; k++) {
            icmp[8 + k] = (uint8_t)(0x41 + (k % 26));
        }
        wr16be(icmp + 2, cksum16(icmp, 40U));
        build_ipv4_hdr(pkt + 14, IP_PROTO_ICMP, 40U, vtnet_cfg.ip, ip);

        uint64_t t0 = read_time();
        if (vtnet_send_frame(pkt, sizeof(pkt)) != 0) {
            continue;
        }
        uint64_t end = t0 + 15000000ULL;
        int got = 0;
        while (read_time() < end) {
            int n = vtnet_recv_frame(rx, sizeof(rx), 2000000ULL);
            if (n >= 14 + 20 + 8 && rd16be(rx + 12) == ETH_P_IP && rx[14 + 9] == IP_PROTO_ICMP) {
                uint8_t ihl = (uint8_t)((rx[14] & 0x0fU) * 4U);
                if (14 + ihl + 8 <= n) {
                    uint8_t *ri = rx + 14 + ihl;
                    if (ri[0] == 0U && rd16be(ri + 4) == 0x4253U && rd16be(ri + 6) == (uint16_t)seq) {
                        uint64_t dt_us = (read_time() - t0) / 10ULL;
                        printf("40 bytes from %u.%u.%u.%u: icmp_seq=%d ttl=%u time=%lu us\n",
                               rx[14 + 12], rx[14 + 13], rx[14 + 14], rx[14 + 15],
                               seq, (unsigned int)rx[14 + 8], (unsigned long)dt_us);
                        ok++;
                        got = 1;
                        break;
                    }
                }
            }
        }
        if (!got) {
            printf("Request timeout for icmp_seq %d\n", seq);
        }
    }
    printf("--- %u.%u.%u.%u ping statistics: %d transmitted, %d received ---\n",
           ip[0], ip[1], ip[2], ip[3], count, ok);
    return ok > 0 ? 0 : -3;
}

int vtnet_dns_query(const char *hostname, uint8_t out_ip[4])
{
    if (!vtnet_cfg.ready || !vtnet_cfg.dhcp_ok) {
        return -1;
    }
    uint8_t dst_mac[6];
    if (vtnet_arp_resolve(vtnet_cfg.gw, dst_mac) != 0) {
        return -2;
    }
    uint8_t pkt[256];
    memset(pkt, 0, sizeof(pkt));
    memcpy(pkt + 0, dst_mac, 6);
    memcpy(pkt + 6, vtnet_cfg.mac, 6);
    wr16be(pkt + 12, ETH_P_IP);

    uint8_t *udp = pkt + 14 + 20;
    uint8_t *dns = udp + 8;
    uint16_t qid = 0x5152U;
    wr16be(dns + 0, qid);
    wr16be(dns + 2, 0x0100U); /* standard query, RD=1 */
    wr16be(dns + 4, 1U);      /* QDCOUNT = 1 */

    size_t o = 12;
    const char *p = hostname;
    while (*p != '\0' && o < 160) {
        size_t lpos = o++;
        size_t llen = 0;
        while (*p != '\0' && *p != '.' && o < 160) {
            dns[o++] = (uint8_t)*p++;
            llen++;
        }
        dns[lpos] = (uint8_t)llen;
        if (*p == '.') {
            p++;
        }
    }
    dns[o++] = 0U;
    wr16be(dns + o, 1U); o += 2; /* QTYPE = A */
    wr16be(dns + o, 1U); o += 2; /* QCLASS = IN */

    uint16_t udp_len = (uint16_t)(8U + o);
    wr16be(udp + 0, 53053U);
    wr16be(udp + 2, 53U);
    wr16be(udp + 4, udp_len);
    wr16be(udp + 6, 0U);
    build_ipv4_hdr(pkt + 14, IP_PROTO_UDP, udp_len, vtnet_cfg.ip, vtnet_cfg.dns);

    if (vtnet_send_frame(pkt, 14U + 20U + udp_len) != 0) {
        return -3;
    }
    static uint8_t rx[FRAME_BUF_SIZE];
    uint64_t end = read_time() + 15000000ULL;
    while (read_time() < end) {
        int n = vtnet_recv_frame(rx, sizeof(rx), 2000000ULL);
        if (n < 14 + 20 + 8 + 12) {
            continue;
        }
        if (rd16be(rx + 12) != ETH_P_IP || rx[14 + 9] != IP_PROTO_UDP) {
            continue;
        }
        uint8_t *rudp = rx + 14 + 20;
        if (rd16be(rudp + 2) != 53053U) {
            continue;
        }
        uint8_t *rdns = rudp + 8;
        size_t dlen = (size_t)(n - (14 + 20 + 8));
        if (rd16be(rdns + 0) != qid) {
            continue;
        }
        uint16_t ancount = rd16be(rdns + 6);
        if (ancount == 0U) {
            return -4;
        }
        /* Skip question */
        size_t pos = 12;
        while (pos < dlen && rdns[pos] != 0U) {
            if ((rdns[pos] & 0xc0U) == 0xc0U) {
                pos += 2;
                break;
            }
            pos += (size_t)rdns[pos] + 1U;
        }
        if (pos < dlen && rdns[pos] == 0U) {
            pos++;
        }
        pos += 4;
        for (uint16_t a = 0; a < ancount && pos + 12 <= dlen; a++) {
            if ((rdns[pos] & 0xc0U) == 0xc0U) {
                pos += 2;
            } else {
                while (pos < dlen && rdns[pos] != 0U) {
                    pos += (size_t)rdns[pos] + 1U;
                }
                pos++;
            }
            if (pos + 10 > dlen) {
                break;
            }
            uint16_t rtype = rd16be(rdns + pos);
            uint16_t rdlen = rd16be(rdns + pos + 8);
            pos += 10;
            if (rtype == 1U && rdlen == 4U && pos + 4 <= dlen) {
                memcpy(out_ip, rdns + pos, 4);
                return 0;
            }
            pos += rdlen;
        }
        return -5;
    }
    return -6;
}

static int vtnet_send_tcp(const uint8_t dst_mac[6], const uint8_t dst_ip[4],
                          uint16_t sport, uint16_t dport,
                          uint32_t seq, uint32_t ack, uint8_t flags,
                          const uint8_t *payload, size_t plen)
{
    static uint8_t pkt[FRAME_BUF_SIZE];
    if (14U + 20U + 20U + plen > sizeof(pkt)) {
        return -1;
    }
    memset(pkt, 0, 14U + 20U + 20U);
    memcpy(pkt + 0, dst_mac, 6);
    memcpy(pkt + 6, vtnet_cfg.mac, 6);
    wr16be(pkt + 12, ETH_P_IP);

    uint8_t *tcp = pkt + 14 + 20;
    wr16be(tcp + 0, sport);
    wr16be(tcp + 2, dport);
    wr32be(tcp + 4, seq);
    wr32be(tcp + 8, ack);
    tcp[12] = 0x50U; /* 20-byte header */
    tcp[13] = flags;
    wr16be(tcp + 14, 8192U);
    if (plen > 0 && payload != NULL) {
        memcpy(tcp + 20, payload, plen);
    }
    uint16_t tcp_len = (uint16_t)(20U + plen);
    wr16be(tcp + 16, l4_cksum(vtnet_cfg.ip, dst_ip, IP_PROTO_TCP, tcp, tcp_len));
    build_ipv4_hdr(pkt + 14, IP_PROTO_TCP, tcp_len, vtnet_cfg.ip, dst_ip);
    return vtnet_send_frame(pkt, 14U + 20U + tcp_len);
}

int vtnet_http_get(const uint8_t ip[4], uint16_t port, const char *host, const char *path)
{
    if (!vtnet_cfg.ready || !vtnet_cfg.dhcp_ok) {
        return -1;
    }
    uint8_t dst_mac[6];
    if (vtnet_arp_resolve(vtnet_cfg.gw, dst_mac) != 0) {
        return -2;
    }
    uint16_t sport = 42080U;
    uint32_t seq = 0x10002000U;
    uint32_t ack = 0;

    /* SYN */
    if (vtnet_send_tcp(dst_mac, ip, sport, port, seq, 0U, 0x02U, NULL, 0) != 0) {
        return -3;
    }
    static uint8_t rx[FRAME_BUF_SIZE];
    uint64_t end = read_time() + 15000000ULL;
    int connected = 0;
    while (read_time() < end) {
        int n = vtnet_recv_frame(rx, sizeof(rx), 2000000ULL);
        if (n < 14 + 20 + 20 || rd16be(rx + 12) != ETH_P_IP || rx[14 + 9] != IP_PROTO_TCP) {
            continue;
        }
        uint8_t *rt = rx + 14 + 20;
        if (rd16be(rt + 2) != sport) {
            continue;
        }
        if ((rt[13] & 0x12U) == 0x12U) { /* SYN|ACK */
            seq++;
            ack = rd32be(rt + 4) + 1U;
            connected = 1;
            break;
        }
    }
    if (!connected) {
        return -4;
    }
    /* ACK */
    vtnet_send_tcp(dst_mac, ip, sport, port, seq, ack, 0x10U, NULL, 0);

    /* Send HTTP/1.0 GET */
    char req[256];
    size_t rlen = 0;
    const char *p1 = "GET ";
    const char *p2 = " HTTP/1.0\r\nHost: ";
    const char *p3 = "\r\nConnection: close\r\n\r\n";
    while (*p1 && rlen < sizeof(req) - 1) req[rlen++] = *p1++;
    while (*path && rlen < sizeof(req) - 1) req[rlen++] = *path++;
    while (*p2 && rlen < sizeof(req) - 1) req[rlen++] = *p2++;
    while (*host && rlen < sizeof(req) - 1) req[rlen++] = *host++;
    while (*p3 && rlen < sizeof(req) - 1) req[rlen++] = *p3++;
    vtnet_send_tcp(dst_mac, ip, sport, port, seq, ack, 0x18U, (const uint8_t *)req, rlen);
    seq += (uint32_t)rlen;

    end = read_time() + 20000000ULL;
    size_t printed = 0;
    while (read_time() < end) {
        int n = vtnet_recv_frame(rx, sizeof(rx), 2000000ULL);
        if (n < 14 + 20 + 20 || rd16be(rx + 12) != ETH_P_IP || rx[14 + 9] != IP_PROTO_TCP) {
            continue;
        }
        uint8_t *rt = rx + 14 + 20;
        if (rd16be(rt + 2) != sport) {
            continue;
        }
        uint16_t ip_total = rd16be(rx + 14 + 2);
        uint8_t tcp_hlen = (uint8_t)((rt[12] >> 4) * 4U);
        if (ip_total > 20U + tcp_hlen) {
            size_t dlen = ip_total - 20U - tcp_hlen;
            uint8_t *dp = rt + tcp_hlen;
            for (size_t i = 0; i < dlen && printed < 512U; i++, printed++) {
                printf("%c", (int)dp[i]);
            }
            ack += (uint32_t)dlen;
            vtnet_send_tcp(dst_mac, ip, sport, port, seq, ack, 0x10U, NULL, 0);
        }
        if ((rt[13] & 0x01U) != 0U) { /* FIN */
            ack++;
            vtnet_send_tcp(dst_mac, ip, sport, port, seq, ack, 0x11U, NULL, 0);
            break;
        }
    }
    if (printed > 0) {
        printf("\n");
    }
    return printed > 0 ? 0 : -5;
}

int vtnet_parse_ipv4(const char *s, uint8_t out[4])
{
    for (int i = 0; i < 4; i++) {
        uint32_t v = 0;
        int digits = 0;
        while (*s >= '0' && *s <= '9') {
            v = v * 10U + (uint32_t)(*s - '0');
            s++;
            digits++;
        }
        if (digits == 0 || v > 255U) {
            return -1;
        }
        out[i] = (uint8_t)v;
        if (i < 3) {
            if (*s != '.') {
                return -1;
            }
            s++;
        }
    }
    return *s == '\0' ? 0 : -1;
}

void vtnet_print_status(void)
{
    if (!vtnet_cfg.ready) {
        printf("vtnet0: not attached\n");
        return;
    }
    printf("vtnet0: flags=UP,RUNNING mmio=0x%lx ether=%x:%x:%x:%x:%x:%x\n",
           (unsigned long)vtnet_cfg.mmio_base,
           vtnet_cfg.mac[0], vtnet_cfg.mac[1], vtnet_cfg.mac[2],
           vtnet_cfg.mac[3], vtnet_cfg.mac[4], vtnet_cfg.mac[5]);
    if (vtnet_cfg.dhcp_ok) {
        printf("        inet %u.%u.%u.%u netmask %u.%u.%u.%u gateway %u.%u.%u.%u dns %u.%u.%u.%u\n",
               vtnet_cfg.ip[0], vtnet_cfg.ip[1], vtnet_cfg.ip[2], vtnet_cfg.ip[3],
               vtnet_cfg.mask[0], vtnet_cfg.mask[1], vtnet_cfg.mask[2], vtnet_cfg.mask[3],
               vtnet_cfg.gw[0], vtnet_cfg.gw[1], vtnet_cfg.gw[2], vtnet_cfg.gw[3],
               vtnet_cfg.dns[0], vtnet_cfg.dns[1], vtnet_cfg.dns[2], vtnet_cfg.dns[3]);
    } else {
        printf("        inet (unassigned)\n");
    }
    printf("        tx_packets=%lu rx_packets=%lu\n",
           (unsigned long)vtnet_cfg.tx_packets,
           (unsigned long)vtnet_cfg.rx_packets);
}
