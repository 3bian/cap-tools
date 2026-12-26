// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT
//
// Purecap RV64Y CHERI-Zephyr + VirtIO-net networking self-test (OS-006).
// Uses capability-bounded MMIO via cheri_build_device_cap() to acquire a DHCP
// lease and exchange ICMP echo packets with examples/cap-riscv/net-bridge.py.

#include <zephyr/kernel.h>
#include <zephyr/arch/riscv/csr.h>
#include <zephyr/arch/riscv/cheri/cheri_funcs.h>
#include <stdio.h>
#include <stdint.h>
#include <string.h>

extern const char *z_riscv_mcause_str(unsigned long cause);

#define SIFIVE_TEST_ADDR 0x00100000UL
#define SIFIVE_TEST_PASS 0x5555U
#define SIFIVE_TEST_FAIL 0x3333U
#define VIRTIO_NET_MMIO  0x10001000UL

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
static uint8_t guest_mac[6] = { 0x52, 0x54, 0x00, 0x12, 0x34, 0x57 };
static uint8_t guest_ip[4];
static uint8_t gw_ip[4] = { 10, 0, 2, 2 };

static void sifive_test_exit(uint32_t code)
{
	volatile uint32_t *finisher =
		(volatile uint32_t *)cheri_build_device_cap(SIFIVE_TEST_ADDR, 0x1000);
	*finisher = (code == 0) ? SIFIVE_TEST_PASS : (((code & 0x7fffU) << 16) | SIFIVE_TEST_FAIL);
	for (;;) {
	}
}

void k_sys_fatal_error_handler(unsigned int reason, const struct arch_esf *esf)
{
	unsigned long cause = csr_read(mcause);
	(void)esf;
	printk("FATAL: reason=%u mcause=%lu (%s)\n", reason, cause, z_riscv_mcause_str(cause));
	sifive_test_exit((uint32_t)(cause ? cause : 1U));
}

static inline uint32_t mmio_r32(uint32_t off)
{
	return *(volatile uint32_t *)(vtnet_mmio + off);
}

static inline void mmio_w32(uint32_t off, uint32_t v)
{
	*(volatile uint32_t *)(vtnet_mmio + off) = v;
}

static inline uint16_t be16(const uint8_t *p)
{
	return (uint16_t)(((uint16_t)p[0] << 8) | p[1]);
}

static inline void put_be16(uint8_t *p, uint16_t v)
{
	p[0] = (uint8_t)(v >> 8);
	p[1] = (uint8_t)(v & 0xffU);
}

static inline void put_be32(uint8_t *p, uint32_t v)
{
	p[0] = (uint8_t)(v >> 24);
	p[1] = (uint8_t)((v >> 16) & 0xffU);
	p[2] = (uint8_t)((v >> 8) & 0xffU);
	p[3] = (uint8_t)(v & 0xffU);
}

static uint16_t inet_csum(const uint8_t *data, size_t len)
{
	uint32_t sum = 0;
	for (size_t i = 0; i + 1 < len; i += 2) {
		sum += ((uint32_t)data[i] << 8) | data[i + 1];
	}
	if (len & 1U) {
		sum += (uint32_t)data[len - 1] << 8;
	}
	while (sum >> 16) {
		sum = (sum & 0xffffU) + (sum >> 16);
	}
	return (uint16_t)(~sum & 0xffffU);
}

static void setup_queue(uint32_t qsel, void *desc, void *avail, void *used)
{
	uint64_t da = (uint64_t)__builtin_cheri_address_get(desc);
	uint64_t aa = (uint64_t)__builtin_cheri_address_get(avail);
	uint64_t ua = (uint64_t)__builtin_cheri_address_get(used);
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
	vtnet_mmio = (volatile uint8_t *)cheri_build_device_cap(VIRTIO_NET_MMIO, 0x1000);
	if (!__builtin_cheri_tag_get((void *)vtnet_mmio)) {
		return -2;
	}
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
	mmio_w32(VIRTIO_MMIO_STATUS,
		 VIRTIO_STATUS_ACK | VIRTIO_STATUS_DRIVER | VIRTIO_STATUS_FEATURES_OK);
	for (int i = 0; i < 6; i++) {
		guest_mac[i] = vtnet_mmio[VIRTIO_MMIO_CONFIG + (uint32_t)i];
	}
	for (uint32_t i = 0; i < VQ_SIZE; i++) {
		rx_desc[i].addr = (uint64_t)__builtin_cheri_address_get(rx_bufs[i]);
		rx_desc[i].len = FRAME_BUF_SIZE;
		rx_desc[i].flags = VIRTQ_DESC_F_WRITE;
		rx_desc[i].next = 0;
		rx_avail.ring[i] = (uint16_t)i;
	}
	rx_avail.idx = VQ_SIZE;
	setup_queue(0U, rx_desc, &rx_avail, &rx_used);
	setup_queue(1U, tx_desc, &tx_avail, &tx_used);
	mmio_w32(VIRTIO_MMIO_STATUS,
		 VIRTIO_STATUS_ACK | VIRTIO_STATUS_DRIVER |
		 VIRTIO_STATUS_FEATURES_OK | VIRTIO_STATUS_DRIVER_OK);
	mmio_w32(VIRTIO_MMIO_QUEUE_NOTIFY, 0U);
	return 0;
}

static void vtnet_tx(const uint8_t *frame, size_t len)
{
	memset(tx_buf, 0, VNET_HDR_LEN);
	memcpy(tx_buf + VNET_HDR_LEN, frame, len);
	uint16_t slot = tx_avail.idx % VQ_SIZE;
	tx_desc[slot].addr = (uint64_t)__builtin_cheri_address_get(tx_buf);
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
	if (rx_used.idx == rx_last_used) {
		return 0;
	}
	uint16_t slot = rx_last_used % VQ_SIZE;
	uint32_t id = rx_used.ring[slot].id % VQ_SIZE;
	uint32_t total = rx_used.ring[slot].len;
	rx_last_used++;
	int flen = 0;
	if (total > VNET_HDR_LEN) {
		size_t copy = total - VNET_HDR_LEN;
		if (copy > max_len) {
			copy = max_len;
		}
		memcpy(out, rx_bufs[id] + VNET_HDR_LEN, copy);
		flen = (int)copy;
	}
	uint16_t aslot = rx_avail.idx % VQ_SIZE;
	rx_avail.ring[aslot] = (uint16_t)id;
	__asm__ __volatile__("fence rw, rw" ::: "memory");
	rx_avail.idx++;
	mmio_w32(VIRTIO_MMIO_QUEUE_NOTIFY, 0U);
	return flen;
}

static void send_dhcp_discover(uint32_t xid)
{
	static uint8_t pkt[342];
	memset(pkt, 0, sizeof(pkt));
	memset(pkt, 0xff, 6);
	memcpy(pkt + 6, guest_mac, 6);
	put_be16(pkt + 12, 0x0800U);
	uint8_t *ip = pkt + 14;
	ip[0] = 0x45U;
	put_be16(ip + 2, sizeof(pkt) - 14U);
	ip[8] = 64U;
	ip[9] = 17U;
	memset(ip + 16, 0xff, 4);
	put_be16(ip + 10, inet_csum(ip, 20U));
	uint8_t *udp = ip + 20;
	put_be16(udp + 0, 68U);
	put_be16(udp + 2, 67U);
	put_be16(udp + 4, sizeof(pkt) - 34U);
	uint8_t *dhcp = udp + 8;
	dhcp[0] = 1U;
	dhcp[1] = 1U;
	dhcp[2] = 6U;
	put_be32(dhcp + 4, xid);
	memcpy(dhcp + 28, guest_mac, 6);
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
	memcpy(pkt + 6, guest_mac, 6);
	put_be16(pkt + 12, 0x0800U);
	uint8_t *ip = pkt + 14;
	ip[0] = 0x45U;
	put_be16(ip + 2, sizeof(pkt) - 14U);
	ip[8] = 64U;
	ip[9] = 1U;
	memcpy(ip + 12, guest_ip, 4);
	memcpy(ip + 16, gw_ip, 4);
	put_be16(ip + 10, inet_csum(ip, 20U));
	uint8_t *icmp = ip + 20;
	icmp[0] = 8U;
	put_be16(icmp + 4, 0x1235U);
	put_be16(icmp + 6, seq);
	put_be16(icmp + 2, inet_csum(icmp, 40U));
	vtnet_tx(pkt, sizeof(pkt));
}

int main(void)
{
	static uint8_t rx[FRAME_BUF_SIZE];
	printf("CHERI-Zephyr RV64Y+Net selftest on %s\n", CONFIG_BOARD);
	if (vtnet_init() != 0) {
		printk("FAIL: capability-bounded virtio-net init failed\n");
		sifive_test_exit(20);
	}
	printk("NET: mmio_tag=%d mac=%02x:%02x:%02x:%02x:%02x:%02x\n",
	       (int)__builtin_cheri_tag_get((void *)vtnet_mmio),
	       guest_mac[0], guest_mac[1], guest_mac[2],
	       guest_mac[3], guest_mac[4], guest_mac[5]);

	send_dhcp_discover(0x43485a50U);
	int got_dhcp = 0;
	for (int tries = 0; tries < 200 && !got_dhcp; tries++) {
		int n = vtnet_rx_poll(rx, sizeof(rx));
		if (n >= 282 && be16(rx + 12) == 0x0800U && rx[23] == 17U && be16(rx + 36) == 68U) {
			memcpy(guest_ip, rx + 58, 4);
			got_dhcp = 1;
			break;
		}
		k_sleep(K_MSEC(5));
	}
	if (!got_dhcp) {
		printk("FAIL: DHCP Offer timeout\n");
		sifive_test_exit(21);
	}
	printk("DHCP: offered ip=%u.%u.%u.%u\n", guest_ip[0], guest_ip[1], guest_ip[2], guest_ip[3]);

	int replies = 0;
	for (uint16_t seq = 1; seq <= 2; seq++) {
		send_icmp_echo(seq);
		for (int tries = 0; tries < 100; tries++) {
			int n = vtnet_rx_poll(rx, sizeof(rx));
			if (n >= 42 && be16(rx + 12) == 0x0800U && rx[23] == 1U && rx[34] == 0U) {
				replies++;
				break;
			}
			k_sleep(K_MSEC(5));
		}
	}
	printk("PING: replies=%d/2\n", replies);
	if (replies != 2) {
		printk("FAIL: ICMP ping failed\n");
		sifive_test_exit(22);
	}
	printk("PASS: CHERI-Zephyr RV64Y+Net DHCP and ping succeeded\n");
	sifive_test_exit(0);
	return 0;
}
