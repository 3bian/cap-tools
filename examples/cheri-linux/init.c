// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

typedef __SIZE_TYPE__ size_t;
typedef __UINT64_TYPE__ uint64_t;
typedef __UINTPTR_TYPE__ uintptr_t;

#define SYS_write       64L
#define SYS_exit_group  94L
#define SYS_getpid      172L
#define SYS_reboot      142L

#define LINUX_REBOOT_MAGIC1         0xfee1deadL
#define LINUX_REBOOT_MAGIC2         672274793L
#define LINUX_REBOOT_CMD_POWER_OFF  0x4321fedcL

static long linux_syscall3(long nr, long a0, long a1, long a2)
{
    register long x10 __asm__("a0") = a0;
    register long x11 __asm__("a1") = a1;
    register long x12 __asm__("a2") = a2;
    register long x17 __asm__("a7") = nr;
    __asm__ volatile("ecall"
                     : "+r"(x10)
                     : "r"(x11), "r"(x12), "r"(x17)
                     : "memory");
    return x10;
}

static long linux_write_ptr(int fd, const void *buf, size_t len)
{
    register long x10 __asm__("a0") = (long)fd;
    register const void *x11 __asm__("a1") = buf;
    register long x12 __asm__("a2") = (long)len;
    register long x17 __asm__("a7") = SYS_write;
    __asm__ volatile("ecall"
                     : "+r"(x10)
                     : "C"(x11), "r"(x12), "r"(x17)
                     : "memory");
    return x10;
}

static long linux_syscall0(long nr)
{
    register long x10 __asm__("a0");
    register long x17 __asm__("a7") = nr;
    __asm__ volatile("ecall"
                     : "=r"(x10)
                     : "r"(x17)
                     : "memory");
    return x10;
}

static size_t cstr_len(const char *s)
{
    size_t n = 0;
    while (s[n] != '\0') {
        n++;
    }
    return n;
}

static void puts_fd1(const char *s)
{
    (void)linux_write_ptr(1, s, cstr_len(s));
}

static char g_buffer[64];

static int run_cheri_selftest(void)
{
    int failures = 0;
    volatile uint64_t stack_probe = 0x1122334455667788ULL;

    if (sizeof(void *) != 16 || sizeof(uintptr_t) != 16) {
        puts_fd1("[FAIL] purecap pointer width != 16\n");
        failures++;
    } else {
        puts_fd1("[PASS] purecap pointer width == 16 bytes (RV64Y)\n");
    }

    int stack_tag = (int)__builtin_cheri_tag_get((void *)&stack_probe);
    int global_tag = (int)__builtin_cheri_tag_get((void *)g_buffer);
    if (stack_tag != 1 || global_tag != 1) {
        puts_fd1("[FAIL] stack or global capability tag invalid\n");
        failures++;
    } else {
        puts_fd1("[PASS] stack and global capabilities have valid tags\n");
    }

    char *narrow = (char *)__builtin_cheri_bounds_set(g_buffer, 32);
    size_t narrow_len = __builtin_cheri_length_get(narrow);
    int narrow_tag = (int)__builtin_cheri_tag_get(narrow);
    size_t orig_addr = __builtin_cheri_address_get(g_buffer);
    size_t narrow_addr = __builtin_cheri_address_get(narrow);
    narrow[0] = 'C';
    narrow[31] = 'Y';
    if (narrow_tag != 1 || narrow_len != 32 || narrow_addr != orig_addr ||
        narrow[0] != 'C' || narrow[31] != 'Y') {
        puts_fd1("[FAIL] capability bounds narrowing check failed\n");
        failures++;
    } else {
        puts_fd1("[PASS] capability bounds narrowed to 32 bytes (tag=1)\n");
    }

    void *ro_cap = __builtin_cheri_perms_and(
        narrow, ~((size_t)__CHERI_CAP_PERMISSION_WRITE__));
    size_t ro_perms = __builtin_cheri_perms_get(ro_cap);
    int ro_tag = (int)__builtin_cheri_tag_get(ro_cap);
    if (ro_tag != 1 ||
        (ro_perms & (size_t)__CHERI_CAP_PERMISSION_WRITE__) != 0 ||
        (ro_perms & (size_t)__CHERI_CAP_PERMISSION_READ__) == 0) {
        puts_fd1("[FAIL] capability permission attenuation failed\n");
        failures++;
    } else {
        puts_fd1("[PASS] capability WRITE permission cleared, READ preserved\n");
    }

    void *untagged = __builtin_cheri_tag_clear(narrow);
    if (__builtin_cheri_tag_get(untagged) != 0) {
        puts_fd1("[FAIL] capability tag clear failed\n");
        failures++;
    } else {
        puts_fd1("[PASS] capability tag clear sets tag=0\n");
    }

    return failures;
}

void init_main(void)
{
    puts_fd1("CAP CHERI-Linux RV64Y purecap /init starting...\n");
    int failures = run_cheri_selftest();
    if (failures == 0) {
        puts_fd1("CAP CHERI-Linux RV64Y purecap self-test: ALL PASSED\n");
    } else {
        puts_fd1("CAP CHERI-Linux RV64Y purecap self-test: FAILED\n");
    }

    if (linux_syscall0(SYS_getpid) == 1) {
        (void)linux_syscall3(SYS_reboot,
                             LINUX_REBOOT_MAGIC1,
                             LINUX_REBOOT_MAGIC2,
                             LINUX_REBOOT_CMD_POWER_OFF);
    }
    (void)linux_syscall3(SYS_exit_group, (long)failures, 0, 0);
    for (;;) {
        __asm__ volatile("nop");
    }
}
