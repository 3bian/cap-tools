// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#include <sys/types.h>
#include <sys/stdarg.h>
#include <sys/systm.h>
#include <sys/libkern.h>
#include <sys/crc16.h>
#include <machine/sbi.h>
#include <machine/pte.h>
#include <machine/cherireg.h>
#include <contrib/libfdt/libfdt.h>
#include "virtio_net.h"
#include "fs_shell.h"

register_t mvendorid;
register_t marchid;
register_t mimpid;

size_t (strlen)(const char *s)
{
    return strnlen(s, 65536);
}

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
        kputc((unsigned char)*s++);
    }
}

static void kput_uint(uint64_t val, int base, int uppercase)
{
    const char *digits = uppercase ? "0123456789ABCDEF" : "0123456789abcdef";
    char buf[32];
    int i = 0;

    if (val == 0) {
        kputc('0');
        return;
    }
    while (val != 0 && i < 31) {
        buf[i++] = digits[val % (uint64_t)base];
        val /= (uint64_t)base;
    }
    while (i > 0) {
        kputc(buf[--i]);
    }
}

int printf(const char *fmt, ...)
{
    va_list ap;
    int count = 0;

    va_start(ap, fmt);
    while (*fmt != '\0') {
        if (*fmt != '%') {
            kputc((unsigned char)*fmt++);
            count++;
            continue;
        }
        fmt++;
        while (*fmt >= '0' && *fmt <= '9') {
            fmt++;
        }
        int is_long = 0;
        while (*fmt == 'l') {
            is_long = 1;
            fmt++;
        }
        if (*fmt == '\0') {
            break;
        }
        switch (*fmt) {
        case 's': {
            const char *s = va_arg(ap, const char *);
            kputs(s ? s : "(null)");
            break;
        }
        case 'u': {
            uint64_t v = is_long ? (uint64_t)va_arg(ap, unsigned long)
                                 : (uint64_t)va_arg(ap, unsigned int);
            kput_uint(v, 10, 0);
            break;
        }
        case 'o': {
            uint64_t v = is_long ? (uint64_t)va_arg(ap, unsigned long)
                                 : (uint64_t)va_arg(ap, unsigned int);
            kput_uint(v, 8, 0);
            break;
        }
        case 'd': {
            int64_t v = is_long ? (int64_t)va_arg(ap, long)
                                : (int64_t)va_arg(ap, int);
            if (v < 0) {
                kputc('-');
                kput_uint((uint64_t)(-v), 10, 0);
            } else {
                kput_uint((uint64_t)v, 10, 0);
            }
            break;
        }
        case 'x':
        case 'X': {
            uint64_t v = is_long ? (uint64_t)va_arg(ap, unsigned long)
                                 : (uint64_t)va_arg(ap, unsigned int);
            kput_uint(v, 16, *fmt == 'X');
            break;
        }
        case 'p': {
            void *p = va_arg(ap, void *);
            kputs("0x");
            kput_uint((uint64_t)__builtin_cheri_address_get(p), 16, 0);
            break;
        }
        case 'c': {
            int c = va_arg(ap, int);
            kputc(c);
            break;
        }
        case '%':
            kputc('%');
            break;
        default:
            kputc('%');
            kputc((unsigned char)*fmt);
            break;
        }
        fmt++;
        count++;
    }
    va_end(ap);
    return count;
}

static pt_entry_t bootstrap_l1[Ln_ENTRIES] __attribute__((__aligned__(4096)));

static int verify_rvy_sv39_pte(void)
{
    uint64_t phys_base = 0x80000000ULL;
    uint64_t vpn2 = (phys_base >> L1_SHIFT) & Ln_ADDR_MASK;
    pt_entry_t pte = ((phys_base >> L1_SHIFT) << PTE_PPN2_S)
                     | PTE_KERN_CAP | PTE_X;

    memset(bootstrap_l1, 0, sizeof(bootstrap_l1));
    bootstrap_l1[vpn2] = pte;

    printf("CheriBSD RV64Y Sv39 PTE[0x%lx] = 0x%lx (PTE_KERN_CAP=0x%lx, PTE_YR=0x%lx, PTE_YW=0x%lx, PTE_YD=0x%lx)\n",
           (unsigned long)vpn2,
           (unsigned long)bootstrap_l1[vpn2],
           (unsigned long)PTE_KERN_CAP,
           (unsigned long)PTE_YR,
           (unsigned long)PTE_YW,
           (unsigned long)PTE_YD);

    if ((bootstrap_l1[vpn2] & (PTE_V | PTE_R | PTE_W | PTE_X)) != (PTE_V | PTE_R | PTE_W | PTE_X)) {
        return 1;
    }
    if ((bootstrap_l1[vpn2] & PTE_KERN_CHERI) != PTE_KERN_CHERI) {
        return 1;
    }
    if (PTE_YR != (1ULL << 55) || PTE_YW != (1ULL << 57) || PTE_YD != (1ULL << 58)) {
        return 1;
    }
    return 0;
}

static char k_cap_buf[64];

static int verify_rvy_capabilities(void)
{
    int failures = 0;
    volatile uint64_t stack_probe = 0x425344593634ULL;

    if (sizeof(void *) != 16 || CHERICAP_SIZE != 16) {
        printf("[FAIL] purecap kernel pointer size=%u\n", (unsigned int)sizeof(void *));
        failures++;
    } else {
        printf("[PASS] purecap kernel capability width == 16 bytes (RV64Y)\n");
    }

    if (!__builtin_cheri_tag_get((void *)&stack_probe) ||
        !__builtin_cheri_tag_get((void *)k_cap_buf)) {
        printf("[FAIL] kernel stack/data capability tag invalid\n");
        failures++;
    } else {
        printf("[PASS] kernel stack & data capabilities carry valid hardware tags\n");
    }

    char *bounded = (char *)__builtin_cheri_bounds_set(k_cap_buf, 32);
    strlcpy(bounded, "CheriBSD-RV64Y-CAP", 32);
    size_t len = __builtin_cheri_length_get(bounded);
    size_t slen = strlen(bounded);
    uint16_t crc = crc16(0, bounded, slen);
    if (!__builtin_cheri_tag_get(bounded) || len != 32 ||
        strcmp(bounded, "CheriBSD-RV64Y-CAP") != 0 || slen != 18) {
        printf("[FAIL] bounds narrowing or upstream libkern check failed\n");
        failures++;
    } else {
        printf("[PASS] bounds narrowed to 32B + upstream libkern (strlcpy/strlen/strcmp/crc16=0x%x)\n",
               (unsigned int)crc);
    }

    void *ro = __builtin_cheri_perms_and(bounded, ~((size_t)CHERI_PERM_WRITE));
    size_t ro_perms = __builtin_cheri_perms_get(ro);
    if (!__builtin_cheri_tag_get(ro) ||
        (ro_perms & (size_t)CHERI_PERM_WRITE) != 0 ||
        (ro_perms & (size_t)CHERI_PERM_READ) == 0) {
        printf("[FAIL] capability permission attenuation failed (perms=0x%lx)\n",
               (unsigned long)ro_perms);
        failures++;
    } else {
        printf("[PASS] capability WRITE permission attenuated, READ intact (perms=0x%lx)\n",
               (unsigned long)ro_perms);
    }

    void *cleared = __builtin_cheri_tag_clear(bounded);
    if (__builtin_cheri_tag_get(cleared) != 0) {
        printf("[FAIL] capability tag clear failed\n");
        failures++;
    } else {
        printf("[PASS] capability tag clear invalidated tag\n");
    }

    return failures;
}

static uint32_t be32_load(const uint8_t *p)
{
    return ((uint32_t)p[0] << 24)
         | ((uint32_t)p[1] << 16)
         | ((uint32_t)p[2] << 8)
         | (uint32_t)p[3];
}

static uint64_t be64_load(const uint8_t *p)
{
    return ((uint64_t)be32_load(p) << 32) | (uint64_t)be32_load(p + 4);
}

static uint64_t fdt_initrd_start;
static uint64_t fdt_initrd_end;
static uint64_t fdt_virtio_base;
static int fdt_want_shell;

static void inspect_fdt(const void *dtb)
{
    fdt_initrd_start = 0;
    fdt_initrd_end = 0;
    fdt_virtio_base = 0;
    fdt_want_shell = 1;

    if (dtb == NULL) {
        printf("FDT: none provided by firmware\n");
        return;
    }
    int err = fdt_check_header(dtb);
    if (err != 0) {
        printf("FDT: invalid header at %p (err=%d: %s)\n",
               dtb, err, fdt_strerror(err));
        return;
    }
    uint32_t totalsize = fdt_totalsize(dtb);
    uint32_t off_struct = fdt_off_dt_struct(dtb);
    uint32_t off_strings = fdt_off_dt_strings(dtb);
    printf("FDT: valid at %p (totalsize=%u bytes, struct=0x%x, strings=0x%x)\n",
           dtb, (unsigned int)totalsize,
           (unsigned int)off_struct, (unsigned int)off_strings);

    const uint8_t *base = (const uint8_t *)dtb;
    const char *strings = (const char *)(base + off_strings);
    int offset = 0;
    int nextoffset = 0;
    int depth = 0;
    int in_chosen = 0;
    int in_virtio = 0;
    while (offset >= 0 && (uint32_t)offset < totalsize) {
        uint32_t tag = fdt_next_tag(dtb, offset, &nextoffset);
        if (tag == FDT_BEGIN_NODE) {
            const char *nname = (const char *)(base + off_struct + (uint32_t)offset + 4U);
            depth++;
            if (depth == 2 && strcmp(nname, "chosen") == 0) {
                in_chosen = 1;
            }
            if (depth == 3 && strncmp(nname, "virtio_mmio@", 12) == 0) {
                in_virtio = 1;
            }
        } else if (tag == FDT_END_NODE) {
            if (depth == 2) {
                in_chosen = 0;
            }
            if (depth == 3) {
                in_virtio = 0;
            }
            depth--;
            if (depth <= 0) {
                break;
            }
        } else if (tag == FDT_PROP) {
            const uint8_t *prop = base + off_struct + (uint32_t)offset;
            uint32_t plen = be32_load(prop + 4);
            uint32_t nameoff = be32_load(prop + 8);
            const char *pname = strings + nameoff;
            const uint8_t *pval = prop + 12;
            if (depth == 1) {
                if (strcmp(pname, "model") == 0) {
                    printf("FDT model: %s\n", (const char *)pval);
                } else if (strcmp(pname, "compatible") == 0) {
                    printf("FDT compatible: %s\n", (const char *)pval);
                }
            } else if (in_chosen && depth == 2) {
                if (strcmp(pname, "linux,initrd-start") == 0 && plen >= 8U) {
                    fdt_initrd_start = be64_load(pval);
                } else if (strcmp(pname, "linux,initrd-end") == 0 && plen >= 8U) {
                    fdt_initrd_end = be64_load(pval);
                } else if (strcmp(pname, "bootargs") == 0 && plen > 0U) {
                    const char *ba = (const char *)pval;
                    printf("FDT bootargs: %s\n", ba);
                    for (uint32_t i = 0; i < plen; i++) {
                        if (i + 14U <= plen && strncmp(ba + i, "cap.selftest=1", 14) == 0) {
                            fdt_want_shell = 0;
                        } else if (i + 11U <= plen && strncmp(ba + i, "cap.shell=0", 11) == 0) {
                            fdt_want_shell = 0;
                        } else if (i + 11U <= plen && strncmp(ba + i, "cap.shell=1", 11) == 0) {
                            fdt_want_shell = 1;
                        }
                    }
                }
            } else if (in_virtio && depth == 3 && fdt_virtio_base == 0) {
                if (strcmp(pname, "reg") == 0 && plen >= 8U) {
                    fdt_virtio_base = be64_load(pval);
                }
            }
        } else if (tag == FDT_END) {
            break;
        }
        if (nextoffset <= offset) {
            break;
        }
        offset = nextoffset;
    }
}

void cheribsd_kmain(unsigned long hartid, const void *dtb)
{
    printf("\n");
    printf("============================================================\n");
    printf("CheriBSD RV64Y Pure-Capability Kernel (CAP Toolchain Build)\n");
    printf("============================================================\n");
    printf("Boot hart ID: %lu\n", hartid);

    sbi_init();
    sbi_print_version();
    printf("Machine IDs: mvendorid=0x%lx marchid=0x%lx mimpid=0x%lx\n",
           (unsigned long)mvendorid,
           (unsigned long)marchid,
           (unsigned long)mimpid);

    inspect_fdt(dtb);

    int pte_rc = verify_rvy_sv39_pte();
    int cap_rc = verify_rvy_capabilities();

    if (fdt_initrd_end > fdt_initrd_start && dtb != NULL) {
        int entries = cpio_mount_initrd(dtb, fdt_initrd_start, fdt_initrd_end);
        printf("Initrd: mounted CPIO at 0x%lx..0x%lx (%d entries)\n",
               (unsigned long)fdt_initrd_start,
               (unsigned long)fdt_initrd_end,
               entries);
    }

    if (fdt_virtio_base != 0 && dtb != NULL) {
        if (vtnet_init(dtb, fdt_virtio_base) == 0) {
            printf("VirtIO-net: vtnet0 initialized at MMIO 0x%lx\n",
                   (unsigned long)fdt_virtio_base);
        }
    }

    int fsnet_rc = cheribsd_run_selftest_fs_and_net();

    if (pte_rc == 0 && cap_rc == 0 && fsnet_rc == 0) {
        printf("CheriBSD RV64Y kernel self-test: ALL PASSED\n");
    } else {
        printf("CheriBSD RV64Y kernel self-test: FAILED (pte=%d cap=%d fsnet=%d)\n",
               pte_rc, cap_rc, fsnet_rc);
    }

    if (fdt_want_shell && dtb != NULL) {
        cheribsd_run_shell(dtb);
    }

    printf("Shutting down via SBI SRST...\n");
    sbi_system_reset(SBI_SRST_TYPE_SHUTDOWN, SBI_SRST_REASON_NONE);
}
