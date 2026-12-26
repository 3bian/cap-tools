// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT
//
// Plain RV64 Linux /init self-test (OS-009).

static long sys_write(int fd, const void *buf, unsigned long len)
{
    register long a0 __asm__("a0") = fd;
    register long a1 __asm__("a1") = (long)buf;
    register long a2 __asm__("a2") = (long)len;
    register long a7 __asm__("a7") = 64;
    __asm__ __volatile__("ecall" : "+r"(a0) : "r"(a1), "r"(a2), "r"(a7) : "memory");
    return a0;
}

static void sys_reboot_poweroff(void)
{
    register long a0 __asm__("a0") = (long)0xfee1deadUL;
    register long a1 __asm__("a1") = 672274793L;
    register long a2 __asm__("a2") = (long)0x4321fedcUL;
    register long a3 __asm__("a3") = 0;
    register long a7 __asm__("a7") = 142;
    __asm__ __volatile__("ecall" : "+r"(a0) : "r"(a1), "r"(a2), "r"(a3), "r"(a7) : "memory");
    for (;;) {}
}

void _start(void)
{
    static const char msg[] = "PASS: Linux RV64 /init executed cleanly\n";
    sys_write(1, msg, sizeof(msg) - 1);
    sys_reboot_poweroff();
}
