// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT
//
// Simple mmap-backed allocator for static purecap RV64Y musl + BusyBox builds.

#define _GNU_SOURCE
#include <errno.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include <sys/mman.h>

struct hdr {
    size_t map_size;
    size_t req_size;
};

static struct hdr *alloc_table[4096];
static void *ptr_table[4096];
static size_t table_used;

void *malloc(size_t n) {
    if (n == 0) n = 1;
    size_t total = ((n + 64 + 4095) & ~(size_t)4095);
    void *p = mmap(NULL, total, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (p == MAP_FAILED) {
        errno = ENOMEM;
        return NULL;
    }
    struct hdr *h = (struct hdr *)p;
    h->map_size = total;
    h->req_size = n;
    void *ret = (void *)((char *)p + 64);
    for (size_t i = 0; i < table_used; i++) {
        if (ptr_table[i] == NULL) {
            alloc_table[i] = h;
            ptr_table[i] = ret;
            return ret;
        }
    }
    if (table_used < 4096) {
        alloc_table[table_used] = h;
        ptr_table[table_used] = ret;
        table_used++;
    }
    return ret;
}

void *__libc_malloc(size_t n) { return malloc(n); }
void *__libc_malloc_impl(size_t n) { return malloc(n); }

void *calloc(size_t nmemb, size_t size) {
    if (size && nmemb > (size_t)-1 / size) {
        errno = ENOMEM;
        return NULL;
    }
    size_t total = nmemb * size;
    void *p = malloc(total);
    if (p) memset(p, 0, total);
    return p;
}

void *__libc_calloc(size_t nmemb, size_t size) { return calloc(nmemb, size); }

void free(void *p) {
    if (!p) return;
    for (size_t i = 0; i < table_used; i++) {
        if (ptr_table[i] == p) {
            struct hdr *h = alloc_table[i];
            ptr_table[i] = NULL;
            alloc_table[i] = NULL;
            munmap(h, h->map_size);
            return;
        }
    }
}

void __libc_free(void *p) { free(p); }

void *realloc(void *p, size_t n) {
    if (!p) return malloc(n);
    if (n == 0) { free(p); return NULL; }
    size_t old_n = 0;
    for (size_t i = 0; i < table_used; i++) {
        if (ptr_table[i] == p) {
            old_n = alloc_table[i]->req_size;
            if (n <= alloc_table[i]->map_size - 64) {
                alloc_table[i]->req_size = n;
                return p;
            }
            break;
        }
    }
    void *np = malloc(n);
    if (!np) return NULL;
    if (old_n) memcpy(np, p, old_n < n ? old_n : n);
    free(p);
    return np;
}

void *__libc_realloc(void *p, size_t n) { return realloc(p, n); }

size_t malloc_usable_size(void *p) {
    for (size_t i = 0; i < table_used; i++) {
        if (ptr_table[i] == p) return alloc_table[i]->req_size;
    }
    return 0;
}

void __malloc_donate(char *start, char *end) { (void)start; (void)end; }
