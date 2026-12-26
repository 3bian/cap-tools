// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#include <zephyr/kernel.h>
#include <zephyr/arch/riscv/csr.h>
#include <stdio.h>
#include <stdint.h>
#include <string.h>

extern const char *z_riscv_mcause_str(unsigned long cause);

#define SIFIVE_TEST_ADDR 0x00100000UL
#define SIFIVE_TEST_PASS 0x5555U
#define SIFIVE_TEST_FAIL 0x3333U

static void sifive_test_exit(uint32_t code)
{
	volatile uint32_t *finisher = (volatile uint32_t *)(uintptr_t)SIFIVE_TEST_ADDR;
	if (code == 0) {
		*finisher = SIFIVE_TEST_PASS;
	} else {
		*finisher = ((code & 0x7fffU) << 16) | SIFIVE_TEST_FAIL;
	}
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

#define WORKER_STACK_SIZE 2048
K_THREAD_STACK_DEFINE(worker_stack, WORKER_STACK_SIZE);
static struct k_thread worker_thread;
static K_SEM_DEFINE(worker_sem, 0, 1);
static K_MUTEX_DEFINE(shared_mutex);
K_MSGQ_DEFINE(test_msgq, sizeof(uint32_t), 4, 4);

static volatile uint32_t shared_counter;

static void worker_entry(void *p1, void *p2, void *p3)
{
	uint32_t val = (uint32_t)(uintptr_t)p1;
	(void)p2;
	(void)p3;

	k_mutex_lock(&shared_mutex, K_FOREVER);
	shared_counter += val;
	k_mutex_unlock(&shared_mutex);

	uint32_t reply = val * 2U;
	k_msgq_put(&test_msgq, &reply, K_FOREVER);
	k_sem_give(&worker_sem);
}

int main(void)
{
	printf("Zephyr RV64 selftest on %s\n", CONFIG_BOARD);

	int64_t t0 = k_uptime_get();
	k_sleep(K_MSEC(10));
	int64_t t1 = k_uptime_get();
	printk("TIMER: t0=%lld t1=%lld delta=%lld ms\n", (long long)t0, (long long)t1,
	       (long long)(t1 - t0));
	if (t1 <= t0) {
		printk("FAIL: timer did not advance\n");
		sifive_test_exit(11);
	}

	k_thread_create(&worker_thread, worker_stack, K_THREAD_STACK_SIZEOF(worker_stack),
			worker_entry, (void *)(uintptr_t)21U, NULL, NULL,
			K_PRIO_PREEMPT(5), 0, K_NO_WAIT);
	int rc = k_sem_take(&worker_sem, K_MSEC(200));
	if (rc != 0) {
		printk("FAIL: worker sem timeout rc=%d\n", rc);
		sifive_test_exit(12);
	}
	uint32_t msg = 0;
	rc = k_msgq_get(&test_msgq, &msg, K_MSEC(50));
	k_thread_join(&worker_thread, K_MSEC(200));
	printk("THREAD: counter=%u msg=%u\n", shared_counter, msg);
	if (rc != 0 || shared_counter != 21U || msg != 42U) {
		printk("FAIL: thread/sync verification failed\n");
		sifive_test_exit(13);
	}

	uint8_t *buf = (uint8_t *)k_malloc(128);
	if (buf == NULL) {
		printk("FAIL: k_malloc failed\n");
		sifive_test_exit(14);
	}
	memset(buf, 0x5a, 128);
	int heap_ok = (buf[0] == 0x5a && buf[127] == 0x5a);
	k_free(buf);
	printk("HEAP: ok=%d\n", heap_ok);
	if (!heap_ok) {
		printk("FAIL: heap verification failed\n");
		sifive_test_exit(15);
	}

	printk("PASS: all Zephyr RV64 checks succeeded\n");
	sifive_test_exit(0);
	return 0;
}
