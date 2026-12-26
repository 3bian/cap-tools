// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT
//
// Plain RV64 FreeBSD + VirtIO-net networking kernel self-test (OS-007).
// Links upstream FreeBSD sbi/libfdt/libkern and exercises VirtIO-net DHCP +
// ICMP ping against examples/cap-riscv/net-bridge.py in cap-riscv.

#include <sys/types.h>
#include <sys/systm.h>
#include <sys/libkern.h>
#include <machine/sbi.h>
#include <contrib/libfdt/libfdt.h>

#define VIRTIO_NET_MMIO               0x10001000UL
#define VIRTIO_MMIO_MAGIC             0x000U
#define VIRTIO_MMIO_DEVICE_ID         0x008U
#define VIRTIO_MMIO_DEVICE_FEATURES   0x010U
#define VIRTIO_MMIO_DEVICE_FEAT_SEL   0x014U
#define VIRTIO_MMIO_DRIVER_FEATURES   0x020U
#define VIRTIO_MMIO_DRIVER_FEAT_SEL   0x024U
#define VIRTIO_MMIO_QUEUE_SEL         0x030U
#define VIRTIO_MMIO_QUEUE_NUM         0x038U
#define VIRTIO_MMIO_QUEUE_READY       0x044U
#define VIRTIO_MMIO_QUEUE_NOTIFY      0x050U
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
static struct virtq_desc rx_desc[VQ_SIZE] __attribute__((__aligned__(4096)));
static struct virtq_avail rx_avail __attribute__((__aligned__(4096)));
static struct virtq_used rx_used __attribute__((__aligned__(4096)));
static uint8_t rx_bufs[VQ_SIZE][FRAME_BUF_SIZE] __attribute__((__aligned__(64)));
static uint16_t rx_last_used;
static struct virtq_desc tx_desc[VQ_SIZE] __attribute__((__aligned__(4096)));
static struct virtq_avail tx_avail __attribute__((__aligned__(4096)));
static struct virtq_used tx_used __attribute__((__aligned__(4096)));
static uint8_t tx_buf[FRAME_BUF_SIZE] __attribute__((__aligned__(64)));
static uint8_t guest_mac[6] = { 0x52, 0x54, 0x00, 0x12, 0x34, 0x58 };
static uint8_t guest_ip[4];
static uint8_t gw_ip[4] = { 10, 0, 2, 2 };

static void kputc(int ch)
{
    if (ch == '\n') {
        sbi_console_putchar('\r');
    }
    sbi_console_putchar(ch);
}

static void kputs(const char *s)
{
    while (*s != '\0') {
        kputc(*s++);
    }
}

static void kput_u64(uint64_t v)
{
    char buf[24];
    int i = 0;
    if (v == 0) {
        kputc('0');
        return;
    }
    while (v != 0) {
        buf[i++] = (char)('0' + (v % 10));
        v /= 10;
    }
    while (i > 0) {
        kputc(buf[--i]);
    }
}

void panic(const char *fmt, ...)
{
    kputs("PANIC: ");
    kputs(fmt ? fmt : "(null)");
    kputc('\n');
    sbi_system_reset(SBI_SRST_TYPE_SHUTDOWN, SBI_SRST_REASON_SYSTEM_FAILURE);
    for (;;) {}
}

int printf(const char *fmt, ...)
{
    if (fmt != NULL) {
        kputs(fmt);
    }
    return 0;
}

static inline uint32_t mmio_r32(uint32_t off) { return *(volatile uint32_t *)(vtnet_mmio + off); }
static inline void mmio_w32(uint32_t off, uint32_t v) { *(volatile uint32_t *)(vtnet_mmio + off) = v; }
static inline uint16_t be16(const uint8_t *p) { return (uint16_t)(((uint16_t)p[0] << 8) | p[1]); }
static inline void put_be16(uint8_t *p, uint16_t v) { p[0] = (uint8_t)(v >> 8); p[1] = (uint8_t)(v & 0xffU); }
static inline void put_be32(uint8_t *p, uint32_t v) {
    p[0] = (uint8_t)(v >> 24); p[1] = (uint8_t)((v >> 16) & 0xffU);
    p[2] = (uint8_t)((v >> 8) & 0xffU); p[3] = (uint8_t)(v & 0xffU);
}

static uint16_t inet_csum(const uint8_t *data, size_t len)
{
    uint32_t sum = 0;
    for (size_t i = 0; i + 1 < len; i += 2) sum += ((uint32_t)data[i] << 8) | data[i + 1];
    if (len & 1U) sum += (uint32_t)data[len - 1] << 8;
    while (sum >> 16) sum = (sum & 0xffffU) + (sum >> 16);
    return (uint16_t)(~sum & 0xffffU);
}

static void setup_queue(uint32_t qsel, void *desc, void *avail, void *used)
{
    uint64_t da = (uint64_t)(uintptr_t)desc;
    uint64_t aa = (uint64_t)(uintptr_t)avail;
    uint64_t ua = (uint64_t)(uintptr_t)used;
    mmio_w32(VIRTIO_MMIO_QUEUE_SEL, qsel);
    mmio_w32(VIRTIO_MMIO_QUEUE_NUM, VQ_SIZE);
    mmio_w32(VIRTIO_MMIO_QUEUE_DESC_LOW, (uint32_t)da);
    mmio_w32(VIRTIO_MMIO_QUEUE_DESC_HIGH, (uint32_t)(da >> 32));
    mmio_w32(VIRTIO_MMIO_QUEUE_AVAIL_LOW, (uint32_t)aa);
    mmio_w32(VIRTIO_MMIO_QUEUE_AVAIL_HIGH, (uint32_t)(aa >> 32));
    mmio_w32(VIRTIO_MMIO_QUEUE_USED_LOW, (uint32_t)ua);
    mmio_w32(VIRTIO_MMIO_QUEUE_USED_HIGH, (uint32_t)(ua >> 32));
    mmio_w32(VIRTIO_MMIO_QUEUE_READY, 1U);
}

static int vtnet_init(void)
{
    vtnet_mmio = (volatile uint8_t *)(uintptr_t)VIRTIO_NET_MMIO;
    if (mmio_r32(VIRTIO_MMIO_MAGIC) != VIRTIO_MAGIC_VALUE ||
        mmio_r32(VIRTIO_MMIO_DEVICE_ID) != 1U) {
        return -1;
    }
    mmio_w32(VIRTIO_MMIO_STATUS, 0U);
    mmio_w32(VIRTIO_MMIO_STATUS, VIRTIO_STATUS_ACK | VIRTIO_STATUS_DRIVER);
    mmio_w32(VIRTIO_MMIO_DEVICE_FEAT_SEL, 0U);
    uint32_t feat = mmio_r32(VIRTIO_MMIO_DEVICE_FEATURES);
    mmio_w32(VIRTIO_MMIO_DRIVER_FEAT_SEL, 0U);
    mmio_w32(VIRTIO_MMIO_DRIVER_FEATURES, feat & (1U << 5));
    mmio_w32(VIRTIO_MMIO_STATUS, VIRTIO_STATUS_ACK | VIRTIO_STATUS_DRIVER | VIRTIO_STATUS_FEATURES_OK);
    for (int i = 0; i < 6; i++) guest_mac[i] = vtnet_mmio[VIRTIO_MMIO_CONFIG + (uint32_t)i];
    for (uint32_t i = 0; i < VQ_SIZE; i++) {
        rx_desc[i].addr = (uint64_t)(uintptr_t)rx_bufs[i];
        rx_desc[i].len = FRAME_BUF_SIZE;
        rx_desc[i].flags = VIRTQ_DESC_F_WRITE;
        rx_desc[i].next = 0;
        rx_avail.ring[i] = (uint16_t)i;
    }
    rx_avail.idx = VQ_SIZE;
    setup_queue(0U, rx_desc, &rx_avail, &rx_used);
    setup_queue(1U, tx_desc, &tx_avail, &tx_used);
    mmio_w32(VIRTIO_MMIO_STATUS,
             VIRTIO_STATUS_ACK | VIRTIO_STATUS_DRIVER | VIRTIO_STATUS_FEATURES_OK | VIRTIO_STATUS_DRIVER_OK);
    mmio_w32(VIRTIO_MMIO_QUEUE_NOTIFY, 0U);
    return 0;
}

static void vtnet_tx(const uint8_t *frame, size_t len)
{
    memset(tx_buf, 0, VNET_HDR_LEN);
    bcopy(frame, tx_buf + VNET_HDR_LEN, len);
    uint16_t slot = tx_avail.idx % VQ_SIZE;
    tx_desc[slot].addr = (uint64_t)(uintptr_t)tx_buf;
    tx_desc[slot].len = (uint32_t)(VNET_HDR_LEN + len);
    tx_desc[slot].flags = 0;
    tx_desc[slot].next = 0;
    tx_avail.ring[slot] = slot;
    __asm__ __volatile__("fence rw, rw" ::: "memory");
    tx_avail.idx++;
    __asm__ __volatile__("fence rw, rw" ::: "memory");
    mmio_w32(VIRTIO_MMIO_QUEUE_NOTIFY, 1U);
}

static int vtnet_rx_poll(uint8_t *out, size_t max_len)
{
    __asm__ __volatile__("fence rw, rw" ::: "memory");
    if (rx_used.idx == rx_last_used) return 0;
    uint16_t slot = rx_last_used % VQ_SIZE;
    uint32_t id = rx_used.ring[slot].id % VQ_SIZE;
    uint32_t total = rx_used.ring[slot].len;
    rx_last_used++;
    int flen = 0;
    if (total > VNET_HDR_LEN) {
        size_t copy = total - VNET_HDR_LEN;
        if (copy > max_len) copy = max_len;
        bcopy(rx_bufs[id] + VNET_HDR_LEN, out, copy);
        flen = (int)copy;
    }
    uint16_t aslot = rx_avail.idx % VQ_SIZE;
    rx_avail.ring[aslot] = (uint16_t)id;
    __asm__ __volatile__("fence rw, rw" ::: "memory");
    rx_avail.idx++;
    mmio_w32(VIRTIO_MMIO_QUEUE_NOTIFY, 0U);
    return flen;
}

static void delay_spin(void)
{
    for (volatile int i = 0; i < 2000; i++) {}
}

static void send_dhcp_discover(uint32_t xid)
{
    static uint8_t pkt[342];
    memset(pkt, 0, sizeof(pkt));
    memset(pkt, 0xff, 6);
    bcopy(guest_mac, pkt + 6, 6);
    put_be16(pkt + 12, 0x0800U);
    uint8_t *ip = pkt + 14;
    ip[0] = 0x45U;
    put_be16(ip + 2, sizeof(pkt) - 14U);
    ip[8] = 64U; ip[9] = 17U;
    memset(ip + 16, 0xff, 4);
    put_be16(ip + 10, inet_csum(ip, 20U));
    uint8_t *udp = ip + 20;
    put_be16(udp + 0, 68U); put_be16(udp + 2, 67U);
    put_be16(udp + 4, sizeof(pkt) - 34U);
    uint8_t *dhcp = udp + 8;
    dhcp[0] = 1U; dhcp[1] = 1U; dhcp[2] = 6U;
    put_be32(dhcp + 4, xid);
    bcopy(guest_mac, dhcp + 28, 6);
    dhcp[236] = 99U; dhcp[237] = 130U; dhcp[238] = 83U; dhcp[239] = 99U;
    dhcp[240] = 53U; dhcp[241] = 1U; dhcp[242] = 1U;
    dhcp[243] = 255U;
    vtnet_tx(pkt, sizeof(pkt));
}

static void send_icmp_echo(uint16_t seq)
{
    static uint8_t pkt[74];
    memset(pkt, 0, sizeof(pkt));
    memset(pkt, 0xff, 6);
    bcopy(guest_mac, pkt + 6, 6);
    put_be16(pkt + 12, 0x0800U);
    uint8_t *ip = pkt + 14;
    ip[0] = 0x45U;
    put_be16(ip + 2, sizeof(pkt) - 14U);
    ip[8] = 64U; ip[9] = 1U;
    bcopy(guest_ip, ip + 12, 4);
    bcopy(gw_ip, ip + 16, 4);
    put_be16(ip + 10, inet_csum(ip, 20U));
    uint8_t *icmp = ip + 20;
    icmp[0] = 8U;
    put_be16(icmp + 4, 0x4253U);
    put_be16(icmp + 6, seq);
    put_be16(icmp + 2, inet_csum(icmp, 40U));
    vtnet_tx(pkt, sizeof(pkt));
}

void freebsd_kmain(unsigned long hartid, const void *dtb)
{
    static uint8_t rx[FRAME_BUF_SIZE];
    kputs("FreeBSD RV64 (OS-007) booting on hart ");
    kput_u64(hartid);
    kputc('\n');

    if (dtb != NULL && fdt_check_header(dtb) == 0) {
        kputs("FDT: valid device tree header\n");
    } else {
        kputs("FAIL: invalid FDT header\n");
        sbi_system_reset(SBI_SRST_TYPE_SHUTDOWN, SBI_SRST_REASON_SYSTEM_FAILURE);
    }

    if (strcmp("freebsd", "freebsd") != 0 || strncmp("cap-rv64", "cap", 3) != 0) {
        kputs("FAIL: libkern check failed\n");
        sbi_system_reset(SBI_SRST_TYPE_SHUTDOWN, SBI_SRST_REASON_SYSTEM_FAILURE);
    }

    if (vtnet_init() != 0) {
        kputs("FAIL: virtio-net device not found\n");
        sbi_system_reset(SBI_SRST_TYPE_SHUTDOWN, SBI_SRST_REASON_SYSTEM_FAILURE);
    }

    send_dhcp_discover(0x46425344U);
    int got_dhcp = 0;
    for (int tries = 0; tries < 500 && !got_dhcp; tries++) {
        int n = vtnet_rx_poll(rx, sizeof(rx));
        if (n >= 282 && be16(rx + 12) == 0x0800U && rx[23] == 17U && be16(rx + 36) == 68U) {
            bcopy(rx + 58, guest_ip, 4);
            got_dhcp = 1;
            break;
        }
        delay_spin();
    }
    if (!got_dhcp) {
        kputs("FAIL: DHCP Offer timeout\n");
        sbi_system_reset(SBI_SRST_TYPE_SHUTDOWN, SBI_SRST_REASON_SYSTEM_FAILURE);
    }
    kputs("DHCP: offered ip=");
    kput_u64(guest_ip[0]); kputc('.'); kput_u64(guest_ip[1]); kputc('.');
    kput_u64(guest_ip[2]); kputc('.'); kput_u64(guest_ip[3]); kputc('\n');

    int replies = 0;
    for (uint16_t seq = 1; seq <= 2; seq++) {
        send_icmp_echo(seq);
        for (int tries = 0; tries < 300; tries++) {
            int n = vtnet_rx_poll(rx, sizeof(rx));
            if (n >= 42 && be16(rx + 12) == 0x0800U && rx[23] == 1U && rx[34] == 0U) {
                replies++;
                break;
            }
            delay_spin();
        }
    }
    kputs("PING: replies=");
    kput_u64((uint64_t)replies);
    kputs("/2\n");
    if (replies != 2) {
        kputs("FAIL: ICMP ping failed\n");
        sbi_system_reset(SBI_SRST_TYPE_SHUTDOWN, SBI_SRST_REASON_SYSTEM_FAILURE);
    }
    kputs("PASS: FreeBSD RV64+Net DHCP and ping succeeded\n");
    sbi_system_reset(SBI_SRST_TYPE_SHUTDOWN, SBI_SRST_REASON_NONE);
    for (;;) {}
}
