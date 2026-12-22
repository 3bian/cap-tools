// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#include <zephyr/kernel.h>
#include <zephyr/arch/riscv/csr.h>
#include <zephyr/arch/riscv/cheri/cheri_funcs.h>
#include <stdio.h>
#include <stdint.h>
#include <string.h>

#define CAP_PERM_WRITE   ((size_t)__CHERI_CAP_PERMISSION_WRITE__)
#define CAP_PERM_EXECUTE ((size_t)__CHERI_CAP_PERMISSION_EXECUTE__)

extern const char *z_riscv_mcause_str(unsigned long cause);

#define SIFIVE_TEST_ADDR 0x00100000UL
#define SIFIVE_TEST_PASS 0x5555U
#define SIFIVE_TEST_FAIL 0x3333U

static void sifive_test_exit(uint32_t code)
{
	volatile uint32_t *finisher =
		(volatile uint32_t *)cheri_build_device_cap(SIFIVE_TEST_ADDR, 0x1000);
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
static volatile size_t worker_sp_len;
static volatile int worker_sp_tag;

static void worker_entry(void *p1, void *p2, void *p3)
{
	uint32_t val = (uint32_t)(uintptr_t)p1;
	int local_var = 42;
	void *sp_cap = &local_var;
	(void)p2;
	(void)p3;

	worker_sp_tag = (int)__builtin_cheri_tag_get(sp_cap);
	worker_sp_len = __builtin_cheri_length_get(sp_cap);

	k_mutex_lock(&shared_mutex, K_FOREVER);
	shared_counter += val;
	k_mutex_unlock(&shared_mutex);

	uint32_t reply = val * 2U;
	k_msgq_put(&test_msgq, &reply, K_FOREVER);
	k_sem_give(&worker_sem);
}

static uint32_t global_buf[4] = { 0x11, 0x22, 0x33, 0x44 };
static const uint32_t ro_data[4] = { 0xaa, 0xbb, 0xcc, 0xdd };
static uint32_t rw_code_buf[4] = { 0x00008067U, 0x00000013U, 0, 0 };

static void trigger_fault_mode(int mode)
{
	if (mode == 1) {
		volatile uint32_t *bounded =
			(volatile uint32_t *)__builtin_cheri_bounds_set(global_buf, sizeof(global_buf));
		printk("TRIGGER: mode=1 oob-store\n");
		bounded[4] = 0xdeadbeefU;
	} else if (mode == 2) {
		volatile uint32_t *bounded =
			(volatile uint32_t *)__builtin_cheri_bounds_set(global_buf, sizeof(global_buf));
		printk("TRIGGER: mode=2 oob-load\n");
		volatile uint32_t v = bounded[4];
		printk("UNEXPECTED: read %u\n", v);
	} else if (mode == 3) {
		volatile uint32_t *untagged =
			(volatile uint32_t *)__builtin_cheri_tag_clear(global_buf);
		printk("TRIGGER: mode=3 tag-clear\n");
		volatile uint32_t v = untagged[0];
		printk("UNEXPECTED: read %u\n", v);
	} else if (mode == 4) {
		volatile uint32_t *ro_cap = (volatile uint32_t *)__builtin_cheri_perms_and(
			(void *)ro_data, ~CAP_PERM_WRITE);
		printk("TRIGGER: mode=4 ro-write\n");
		ro_cap[0] = 0x12345678U;
	} else if (mode == 5) {
		void (*target_fn)(void) = (void (*)(void))(uintptr_t)rw_code_buf;
		printk("TRIGGER: mode=5 data-exec\n");
		target_fn();
	} else if (mode == 6) {
		uint64_t local_arr[4] = { 1, 2, 3, 4 };
		volatile uint64_t *sp_bounded =
			(volatile uint64_t *)__builtin_cheri_bounds_set(local_arr, sizeof(local_arr));
		printk("TRIGGER: mode=6 stack-oob\n");
		sp_bounded[8] = 0xbadULL;
	}
	printk("FAIL: fault mode %d did not trap!\n", mode);
	sifive_test_exit(99);
}

int main(void)
{
	printf("CHERI-Zephyr selftest on %s (mode=%d)\n", CONFIG_BOARD,
	       CONFIG_CHERI_SELFTEST_FAULT_MODE);

	int local_probe = 0;
	int tag_stack = (int)__builtin_cheri_tag_get(&local_probe);
	int tag_global = (int)__builtin_cheri_tag_get(global_buf);
	int tag_ro = (int)__builtin_cheri_tag_get((void *)ro_data);
	size_t fn_perms = __builtin_cheri_perms_get((void *)(uintptr_t)main);
	size_t rw_perms = __builtin_cheri_perms_get((void *)rw_code_buf);
	void *ro_cap = __builtin_cheri_perms_and((void *)ro_data, ~CAP_PERM_WRITE);
	size_t ro_perms = __builtin_cheri_perms_get(ro_cap);

	printk("CAPS: stack_tag=%d global_tag=%d ro_tag=%d ro_W=%d fn_X=%d fn_W=%d rw_X=%d\n",
	       tag_stack, tag_global, tag_ro,
	       (int)((ro_perms & CAP_PERM_WRITE) != 0),
	       (int)((fn_perms & CAP_PERM_EXECUTE) != 0),
	       (int)((fn_perms & CAP_PERM_WRITE) != 0),
	       (int)((rw_perms & CAP_PERM_EXECUTE) != 0));

	if (!tag_stack || !tag_global || !tag_ro ||
	    (ro_perms & CAP_PERM_WRITE) != 0 ||
	    (fn_perms & CAP_PERM_EXECUTE) == 0 ||
	    (fn_perms & CAP_PERM_WRITE) != 0 ||
	    (rw_perms & CAP_PERM_EXECUTE) != 0) {
		printk("FAIL: capability metadata check failed\n");
		sifive_test_exit(10);
	}

	if (CONFIG_CHERI_SELFTEST_FAULT_MODE != 0) {
		trigger_fault_mode(CONFIG_CHERI_SELFTEST_FAULT_MODE);
		return 0;
	}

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
	printk("THREAD: counter=%u msg=%u worker_sp_tag=%d worker_sp_len=%zu\n",
	       shared_counter, msg, worker_sp_tag, worker_sp_len);
	if (rc != 0 || shared_counter != 21U || msg != 42U || !worker_sp_tag) {
		printk("FAIL: thread/sync verification failed\n");
		sifive_test_exit(13);
	}

	uint8_t *buf = (uint8_t *)k_malloc(128);
	if (buf == NULL || !__builtin_cheri_tag_get(buf)) {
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

	printk("PASS: all CHERI-Zephyr RV64Y checks succeeded\n");
	sifive_test_exit(0);
	return 0;
}
