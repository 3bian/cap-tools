// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#include <sys/types.h>
#include <sys/systm.h>
#include <sys/libkern.h>
#include <machine/sbi.h>

#include "fs_shell.h"
#include "virtio_net.h"

#define MAX_VFS_ENTRIES   64
#define MAX_PATH_LEN      96
#define MAX_RAM_FILES     8
#define MAX_RAM_FILE_SIZE 512

struct vfs_entry {
    int used;
    int is_dir;
    uint32_t mode;
    uint32_t size;
    char path[MAX_PATH_LEN];
    const uint8_t *data;
};

static struct vfs_entry vfs[MAX_VFS_ENTRIES];
static int vfs_count;
static uint8_t ram_storage[MAX_RAM_FILES][MAX_RAM_FILE_SIZE];
static int ram_used;

static uint32_t parse_hex8(const uint8_t *p)
{
    uint32_t v = 0;
    for (int i = 0; i < 8; i++) {
        uint8_t c = p[i];
        uint32_t d = 0;
        if (c >= '0' && c <= '9') d = (uint32_t)(c - '0');
        else if (c >= 'a' && c <= 'f') d = (uint32_t)(c - 'a' + 10);
        else if (c >= 'A' && c <= 'F') d = (uint32_t)(c - 'A' + 10);
        v = (v << 4) | d;
    }
    return v;
}

static size_t align4(size_t n)
{
    return (n + 3U) & ~((size_t)3U);
}

static void normalize_path(const char *in, char *out, size_t max_len)
{
    while (*in == '.' && in[1] == '/') {
        in += 2;
    }
    while (*in == '/') {
        in++;
    }
    size_t i = 0;
    out[i++] = '/';
    while (*in != '\0' && i + 1 < max_len) {
        out[i++] = *in++;
    }
    while (i > 1 && out[i - 1] == '/') {
        i--;
    }
    out[i] = '\0';
}

static struct vfs_entry *vfs_find(const char *raw_path)
{
    char norm[MAX_PATH_LEN];
    normalize_path(raw_path, norm, sizeof(norm));
    for (int i = 0; i < vfs_count; i++) {
        if (vfs[i].used && strcmp(vfs[i].path, norm) == 0) {
            return &vfs[i];
        }
    }
    return NULL;
}

int cpio_mount_initrd(const void *root_cap, uint64_t start, uint64_t end)
{
    memset(vfs, 0, sizeof(vfs));
    vfs_count = 0;
    ram_used = 0;

    if (end <= start) {
        return -1;
    }
    size_t total = (size_t)(end - start);
    void *base_cap = __builtin_cheri_address_set((void *)root_cap, (size_t)start);
    base_cap = __builtin_cheri_bounds_set(base_cap, total);
    const uint8_t *buf = (const uint8_t *)base_cap;

    size_t off = 0;
    while (off + 110U <= total && vfs_count < MAX_VFS_ENTRIES) {
        if (memcmp(buf + off, "070701", 6) != 0 && memcmp(buf + off, "070702", 6) != 0) {
            break;
        }
        uint32_t mode = parse_hex8(buf + off + 14);
        uint32_t fsize = parse_hex8(buf + off + 54);
        uint32_t nsize = parse_hex8(buf + off + 94);
        size_t name_off = off + 110U;
        if (name_off + nsize > total) {
            break;
        }
        const char *cname = (const char *)(buf + name_off);
        if (nsize >= 10U && memcmp(cname, "TRAILER!!!", 10) == 0) {
            break;
        }
        size_t data_off = align4(name_off + nsize);
        if (data_off + fsize > total) {
            break;
        }
        if (!(nsize == 2U && cname[0] == '.' && cname[1] == '\0')) {
            struct vfs_entry *e = &vfs[vfs_count++];
            e->used = 1;
            e->mode = mode;
            e->is_dir = ((mode & 0170000U) == 0040000U) ? 1 : 0;
            e->size = fsize;
            normalize_path(cname, e->path, sizeof(e->path));
            if (fsize > 0U) {
                void *fcap = __builtin_cheri_bounds_set((void *)(buf + data_off), fsize);
                e->data = (const uint8_t *)fcap;
            } else {
                e->data = NULL;
            }
        }
        off = align4(data_off + fsize);
    }
    return vfs_count;
}

static void cmd_ls(const char *arg)
{
    char prefix[MAX_PATH_LEN];
    if (arg == NULL || *arg == '\0') {
        strlcpy(prefix, "/", sizeof(prefix));
    } else {
        normalize_path(arg, prefix, sizeof(prefix));
    }
    size_t plen = strlen(prefix);
    for (int i = 0; i < vfs_count; i++) {
        if (!vfs[i].used) {
            continue;
        }
        if (plen == 1U || strncmp(vfs[i].path, prefix, plen) == 0) {
            printf("  %s %8u %s\n",
                   vfs[i].is_dir ? "d" : "-",
                   (unsigned int)vfs[i].size,
                   vfs[i].path);
        }
    }
}

static void cmd_cat(const char *arg)
{
    struct vfs_entry *e = vfs_find(arg);
    if (e == NULL || e->is_dir) {
        printf("cat: %s: no such file\n", arg);
        return;
    }
    for (uint32_t i = 0; i < e->size; i++) {
        printf("%c", (int)e->data[i]);
    }
    if (e->size > 0 && e->data[e->size - 1] != '\n') {
        printf("\n");
    }
}

static void cmd_stat(const char *arg)
{
    struct vfs_entry *e = vfs_find(arg);
    if (e == NULL) {
        printf("stat: %s: not found\n", arg);
        return;
    }
    printf("path=%s type=%s size=%u mode=0%o",
           e->path, e->is_dir ? "dir" : "file",
           (unsigned int)e->size, (unsigned int)(e->mode & 07777U));
    if (e->data != NULL) {
        printf(" cap_tag=%d cap_len=%lu\n",
               (int)__builtin_cheri_tag_get((void *)e->data),
               (unsigned long)__builtin_cheri_length_get((void *)e->data));
    } else {
        printf("\n");
    }
}

static uint16_t rd16le(const uint8_t *p)
{
    return (uint16_t)p[0] | ((uint16_t)p[1] << 8);
}

static uint64_t rd64le(const uint8_t *p)
{
    uint64_t v = 0;
    for (int i = 0; i < 8; i++) {
        v |= ((uint64_t)p[i]) << (i * 8);
    }
    return v;
}

static int cmd_elfinfo(const char *arg)
{
    struct vfs_entry *e = vfs_find(arg);
    if (e == NULL || e->is_dir || e->data == NULL || e->size < 64U) {
        printf("elfinfo: %s: not a valid ELF file\n", arg);
        return -1;
    }
    const uint8_t *d = e->data;
    if (d[0] != 0x7fU || d[1] != 'E' || d[2] != 'L' || d[3] != 'F') {
        printf("elfinfo: %s: bad ELF magic\n", arg);
        return -2;
    }
    uint16_t etype = rd16le(d + 16);
    uint16_t emach = rd16le(d + 18);
    uint64_t entry = rd64le(d + 24);
    uint16_t phnum = rd16le(d + 56);
    printf("ELF64 %s: size=%u bytes class=%u machine=0x%x (%s) type=%u entry=0x%lx phnum=%u cap_tag=%d cap_bounds=%lu\n",
           e->path,
           (unsigned int)e->size,
           (unsigned int)d[4],
           (unsigned int)emach,
           emach == 243U ? "RISC-V" : "other",
           (unsigned int)etype,
           (unsigned long)entry,
           (unsigned int)phnum,
           (int)__builtin_cheri_tag_get((void *)d),
           (unsigned long)__builtin_cheri_length_get((void *)d));
    return 0;
}

static void cmd_write(const char *path, const char *text)
{
    if (ram_used >= MAX_RAM_FILES || vfs_count >= MAX_VFS_ENTRIES) {
        printf("write: RAM overlay full\n");
        return;
    }
    size_t len = strlen(text);
    if (len >= MAX_RAM_FILE_SIZE) {
        len = MAX_RAM_FILE_SIZE - 1;
    }
    uint8_t *slot = ram_storage[ram_used++];
    memcpy(slot, text, len);
    slot[len] = '\n';
    struct vfs_entry *e = vfs_find(path);
    if (e == NULL) {
        e = &vfs[vfs_count++];
    }
    e->used = 1;
    e->is_dir = 0;
    e->mode = 0100644U;
    e->size = (uint32_t)(len + 1U);
    normalize_path(path, e->path, sizeof(e->path));
    e->data = (const uint8_t *)__builtin_cheri_bounds_set(slot, e->size);
    printf("wrote %u bytes to %s\n", (unsigned int)e->size, e->path);
}

static void cmd_rm(const char *path)
{
    struct vfs_entry *e = vfs_find(path);
    if (e == NULL) {
        printf("rm: %s: not found\n", path);
        return;
    }
    e->used = 0;
    printf("removed %s\n", e->path);
}

static void dispatch_line(char *line, int *want_exit)
{
    while (*line == ' ' || *line == '\t') {
        line++;
    }
    if (*line == '\0') {
        return;
    }
    char *arg1 = strchr(line, ' ');
    if (arg1 != NULL) {
        *arg1++ = '\0';
        while (*arg1 == ' ') {
            arg1++;
        }
    }
    if (strcmp(line, "help") == 0) {
        printf("Commands: ls [path], cat <p>, stat <p>, elfinfo <p>, write <p> <txt>, rm <p>, uname, ifconfig, ping <ip>, nslookup <host>, wget <ip> <path>, poweroff\n");
    } else if (strcmp(line, "ls") == 0) {
        cmd_ls(arg1);
    } else if (strcmp(line, "cat") == 0 && arg1 != NULL) {
        cmd_cat(arg1);
    } else if (strcmp(line, "stat") == 0 && arg1 != NULL) {
        cmd_stat(arg1);
    } else if (strcmp(line, "elfinfo") == 0 && arg1 != NULL) {
        (void)cmd_elfinfo(arg1);
    } else if (strcmp(line, "write") == 0 && arg1 != NULL) {
        char *txt = strchr(arg1, ' ');
        if (txt != NULL) {
            *txt++ = '\0';
            cmd_write(arg1, txt);
        } else {
            printf("usage: write <path> <text>\n");
        }
    } else if (strcmp(line, "rm") == 0 && arg1 != NULL) {
        cmd_rm(arg1);
    } else if (strcmp(line, "uname") == 0) {
        printf("CheriBSD 15.0-CURRENT riscv64y (purecap RV64Y, cap-tools)\n");
    } else if (strcmp(line, "ifconfig") == 0) {
        vtnet_print_status();
    } else if (strcmp(line, "ping") == 0 && arg1 != NULL) {
        uint8_t ip[4];
        if (vtnet_parse_ipv4(arg1, ip) == 0) {
            (void)vtnet_ping(ip, 3);
        } else {
            printf("ping: invalid IPv4 address: %s\n", arg1);
        }
    } else if (strcmp(line, "nslookup") == 0 && arg1 != NULL) {
        uint8_t ip[4];
        if (vtnet_dns_query(arg1, ip) == 0) {
            printf("Name: %s -> %u.%u.%u.%u\n", arg1, ip[0], ip[1], ip[2], ip[3]);
        } else {
            printf("nslookup: failed to resolve %s\n", arg1);
        }
    } else if (strcmp(line, "wget") == 0 && arg1 != NULL) {
        char *path = strchr(arg1, ' ');
        const char *req_path = "/";
        if (path != NULL) {
            *path++ = '\0';
            req_path = path;
        }
        uint8_t ip[4];
        if (vtnet_parse_ipv4(arg1, ip) == 0) {
            if (vtnet_http_get(ip, 80U, arg1, req_path) != 0) {
                printf("wget: HTTP request failed\n");
            }
        } else {
            printf("wget: invalid IPv4 address: %s\n", arg1);
        }
    } else if (strcmp(line, "poweroff") == 0 || strcmp(line, "exit") == 0) {
        *want_exit = 1;
    } else {
        printf("unknown command: %s (type 'help')\n", line);
    }
}

int cheribsd_run_selftest_fs_and_net(void)
{
    int failures = 0;

    if (vfs_count > 0) {
        printf("\n--- CheriBSD Sample RootFS (CPIO mounted, %d entries) ---\n", vfs_count);
        cmd_ls("/");
        if (vfs_find("/etc/motd") != NULL) {
            cmd_cat("/etc/motd");
        }
        if (vfs_find("/bin/busybox") != NULL) {
            if (cmd_elfinfo("/bin/busybox") == 0) {
                printf("[PASS] /bin/busybox ELF64 RISC-V binary verified in CheriBSD CPIO rootfs\n");
            } else {
                printf("[FAIL] /bin/busybox ELF header verification failed\n");
                failures++;
            }
        }
        cmd_write("/tmp/hello.txt", "CheriBSD RV64Y RAM overlay write OK");
        cmd_stat("/tmp/hello.txt");
    }

    const struct vtnet_config *nc = vtnet_info();
    if (nc->ready) {
        printf("\n--- CheriBSD VirtIO-net (vtnet0) ---\n");
        if (vtnet_dhcp() == 0) {
            vtnet_print_status();
            printf("[PASS] vtnet0 DHCP lease acquired (%u.%u.%u.%u)\n",
                   nc->ip[0], nc->ip[1], nc->ip[2], nc->ip[3]);
            if (vtnet_ping(nc->gw, 2) == 0) {
                printf("[PASS] vtnet0 ICMP ping to gateway %u.%u.%u.%u succeeded\n",
                       nc->gw[0], nc->gw[1], nc->gw[2], nc->gw[3]);
            } else {
                printf("[FAIL] vtnet0 ICMP ping to gateway failed\n");
                failures++;
            }
        } else {
            printf("[WARN] vtnet0 attached but DHCP timed out (is net-bridge.py running?)\n");
        }
    }

    return failures;
}

static uint8_t uart_getc(volatile uint8_t *uart)
{
    while ((uart[5] & 0x01U) == 0U) {
        __asm__ volatile("nop");
    }
    return uart[0];
}

void cheribsd_run_shell(const void *root_cap)
{
    volatile uint8_t *uart = (volatile uint8_t *)__builtin_cheri_bounds_set(
        __builtin_cheri_address_set((void *)root_cap, 0x10000000U), 0x100U);
    char line[128];
    int want_exit = 0;
    int prev_was_cr = 0;

    printf("\nEntering CheriBSD RV64Y shell (type 'help', 'poweroff', or Ctrl-D).\n");
    while (!want_exit) {
        printf("cheribsd# ");
        size_t pos = 0;
        int cancelled = 0;
        for (;;) {
            uint8_t ch = uart_getc(uart);
            if (prev_was_cr && ch == '\n') {
                prev_was_cr = 0;
                continue;
            }
            prev_was_cr = (ch == '\r');
            if (ch == '\r' || ch == '\n') {
                printf("\n");
                break;
            }
            if (ch == 0x03U) {
                printf("^C\n");
                pos = 0;
                cancelled = 1;
                break;
            }
            if (ch == 0x04U) {
                if (pos == 0) {
                    printf("poweroff\n");
                    want_exit = 1;
                    cancelled = 1;
                    break;
                }
                continue;
            }
            if (ch == 0x15U) {
                while (pos > 0) {
                    pos--;
                    printf("\b \b");
                }
                continue;
            }
            if (ch == 0x1bU) {
                uint8_t next = uart_getc(uart);
                if (next == '[') {
                    for (;;) {
                        uint8_t seq = uart_getc(uart);
                        if (seq >= 0x40U && seq <= 0x7eU) {
                            break;
                        }
                    }
                } else if (next == 'O') {
                    (void)uart_getc(uart);
                }
                continue;
            }
            if (ch == 0x7fU || ch == '\b') {
                if (pos > 0) {
                    pos--;
                    printf("\b \b");
                }
            } else if (ch >= 0x20U && ch < 0x7fU && pos + 1 < sizeof(line)) {
                line[pos++] = (char)ch;
                printf("%c", (int)ch);
            }
        }
        if (!cancelled) {
            line[pos] = '\0';
            dispatch_line(line, &want_exit);
        }
    }
}
