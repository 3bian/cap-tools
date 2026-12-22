// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

typedef __SIZE_TYPE__ size_t;
typedef __UINT64_TYPE__ uint64_t;
typedef __UINTPTR_TYPE__ uintptr_t;

#define SYS_exit    1L
#define SYS_write   4L

static long fbsd_write(int fd, const void *buf, size_t len)
{
    register long a0 __asm__("a0") = (long)fd;
    register const void *a1 __asm__("a1") = buf;
    register size_t a2 __asm__("a2") = len;
    register long t0 __asm__("t0") = SYS_write;
    __asm__ volatile("ecall"
                     : "+r"(a0)
                     : "C"(a1), "r"(a2), "r"(t0)
                     : "memory");
    return a0;
}

static void fbsd_exit(int code)
{
    register long a0 __asm__("a0") = (long)code;
    register long t0 __asm__("t0") = SYS_exit;
    __asm__ volatile("ecall"
                     : "+r"(a0)
                     : "r"(t0)
                     : "memory");
    for (;;) {
        __asm__ volatile("nop");
    }
}

static size_t str_len(const char *s)
{
    size_t n = 0;
    while (s[n] != '\0') {
        n++;
    }
    return n;
}

static void write_str(const char *s)
{
    (void)fbsd_write(1, s, str_len(s));
}

static char g_sandbox[64];

void _start(void)
{
    int failures = 0;
    volatile uint64_t stack_word = 0x4348455249425344ULL;

    write_str("CAP CheriBSD RV64Y CheriABI purecap userspace example\n");

    if (sizeof(void *) != 16 || sizeof(uintptr_t) != 16) {
        write_str("[FAIL] CheriABI pointer size != 16\n");
        failures++;
    } else {
        write_str("[PASS] CheriABI purecap pointer size == 16 bytes\n");
    }

    if (!__builtin_cheri_tag_get((void *)&stack_word) ||
        !__builtin_cheri_tag_get((void *)g_sandbox)) {
        write_str("[FAIL] stack or global capability untagged\n");
        failures++;
    } else {
        write_str("[PASS] stack and global capabilities tagged\n");
    }

    char *slice = (char *)__builtin_cheri_bounds_set(g_sandbox, 24);
    slice[0] = 'B';
    slice[23] = 'D';
    if (!__builtin_cheri_tag_get(slice) ||
        __builtin_cheri_length_get(slice) != 24 ||
        slice[0] != 'B' || slice[23] != 'D') {
        write_str("[FAIL] subobject bounds check failed\n");
        failures++;
    } else {
        write_str("[PASS] capability bounds narrowed to 24 bytes\n");
    }

    void *ro = __builtin_cheri_perms_and(
        slice, ~((size_t)__CHERI_CAP_PERMISSION_WRITE__));
    if (!__builtin_cheri_tag_get(ro) ||
        (__builtin_cheri_perms_get(ro) & (size_t)__CHERI_CAP_PERMISSION_WRITE__) != 0 ||
        (__builtin_cheri_perms_get(ro) & (size_t)__CHERI_CAP_PERMISSION_READ__) == 0) {
        write_str("[FAIL] permission attenuation failed\n");
        failures++;
    } else {
        write_str("[PASS] WRITE permission attenuated, READ intact\n");
    }

    void *cleared = __builtin_cheri_tag_clear(slice);
    if (__builtin_cheri_tag_get(cleared) != 0) {
        write_str("[FAIL] tag clear failed\n");
        failures++;
    } else {
        write_str("[PASS] tag clear invalidated capability\n");
    }

    if (failures == 0) {
        write_str("CheriBSD CheriABI self-test: ALL PASSED\n");
    } else {
        write_str("CheriBSD CheriABI self-test: FAILED\n");
    }

    fbsd_exit(failures);
}
