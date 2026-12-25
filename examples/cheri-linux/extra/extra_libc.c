// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT
//
// C11 double-precision shims for musl functions that otherwise use 128-bit long double.

#include <ctype.h>
#include <regex.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

size_t regerror(int e, const regex_t *restrict preg, char *restrict buf, size_t size) {
    (void)preg;
    const char *msg = e == 0 ? "No error" : "Regular expression error";
    size_t len = strlen(msg) + 1;
    if (size > 0) {
        size_t n = len < size ? len : size;
        memcpy(buf, msg, n);
        buf[size - 1] = '\0';
    }
    return len;
}

double strtod(const char *restrict s, char **restrict endp) {
    const char *p = s;
    while (isspace((unsigned char)*p)) p++;
    int neg = 0;
    if (*p == '-') { neg = 1; p++; }
    else if (*p == '+') { p++; }
    double val = 0.0;
    int any = 0;
    while (*p >= '0' && *p <= '9') {
        val = val * 10.0 + (double)(*p - '0');
        p++; any = 1;
    }
    if (*p == '.') {
        p++;
        double frac = 0.1;
        while (*p >= '0' && *p <= '9') {
            val += (double)(*p - '0') * frac;
            frac *= 0.1;
            p++; any = 1;
        }
    }
    if (any && (*p == 'e' || *p == 'E')) {
        const char *ep = p + 1;
        int eneg = 0;
        if (*ep == '-') { eneg = 1; ep++; }
        else if (*ep == '+') { ep++; }
        if (*ep >= '0' && *ep <= '9') {
            int exp = 0;
            while (*ep >= '0' && *ep <= '9') {
                if (exp < 1000) exp = exp * 10 + (*ep - '0');
                ep++;
            }
            p = ep;
            while (exp-- > 0) val = eneg ? (val / 10.0) : (val * 10.0);
        }
    }
    if (endp) *endp = (char *)(any ? p : s);
    return neg ? -val : val;
}

float strtof(const char *restrict s, char **restrict endp) {
    return (float)strtod(s, endp);
}

int vfscanf(FILE *restrict f, const char *restrict fmt, va_list ap) {
    int matched = 0;
    int ch = EOF;
    while (*fmt) {
        if (isspace((unsigned char)*fmt)) {
            while (isspace((unsigned char)*fmt)) fmt++;
            while ((ch = fgetc(f)) != EOF && isspace(ch)) {}
            if (ch != EOF) ungetc(ch, f);
            continue;
        }
        if (*fmt != '%') {
            ch = fgetc(f);
            if (ch != (unsigned char)*fmt) {
                if (ch != EOF) ungetc(ch, f);
                break;
            }
            fmt++;
            continue;
        }
        fmt++;
        int suppress = 0;
        if (*fmt == '*') { suppress = 1; fmt++; }
        int width = 0;
        while (*fmt >= '0' && *fmt <= '9') { width = width * 10 + (*fmt - '0'); fmt++; }
        int longs = 0;
        while (*fmt == 'l') { longs++; fmt++; }
        if (*fmt == 'h') { while (*fmt == 'h') fmt++; }
        if (*fmt == 'z') { longs = 1; fmt++; }
        char conv = *fmt++;
        if (conv == '%') {
            ch = fgetc(f);
            if (ch != '%') { if (ch != EOF) ungetc(ch, f); break; }
            continue;
        }
        if (conv == '[') {
            int invert = 0;
            if (*fmt == '^') { invert = 1; fmt++; }
            unsigned char set[256];
            memset(set, 0, sizeof(set));
            if (*fmt == ']') { set[(unsigned char)']'] = 1; fmt++; }
            while (*fmt && *fmt != ']') {
                unsigned char a = (unsigned char)*fmt++;
                if (*fmt == '-' && fmt[1] && fmt[1] != ']') {
                    fmt++;
                    unsigned char b = (unsigned char)*fmt++;
                    for (unsigned int k = a; k <= b; k++) set[k] = 1;
                } else {
                    set[a] = 1;
                }
            }
            if (*fmt == ']') fmt++;
            char *dst = suppress ? NULL : va_arg(ap, char *);
            int i = 0;
            while ((ch = fgetc(f)) != EOF) {
                int in = set[(unsigned char)ch] ? 1 : 0;
                if (invert) in = !in;
                if (!in) { ungetc(ch, f); break; }
                if (dst) dst[i] = (char)ch;
                i++;
                if (width && i >= width) break;
            }
            if (i == 0) return matched ? matched : (ch == EOF ? EOF : 0);
            if (dst) dst[i] = '\0';
            if (!suppress) matched++;
            continue;
        }
        if (conv == 'c') {
            int n = width ? width : 1;
            char *dst = suppress ? NULL : va_arg(ap, char *);
            for (int i = 0; i < n; i++) {
                ch = fgetc(f);
                if (ch == EOF) return matched ? matched : EOF;
                if (dst) dst[i] = (char)ch;
            }
            if (!suppress) matched++;
            continue;
        }
        while ((ch = fgetc(f)) != EOF && isspace(ch)) {}
        if (ch == EOF) return matched ? matched : EOF;
        if (conv == 's') {
            char *dst = suppress ? NULL : va_arg(ap, char *);
            int i = 0;
            while (ch != EOF && !isspace(ch)) {
                if (dst) dst[i] = (char)ch;
                i++;
                if (width && i >= width) break;
                ch = fgetc(f);
            }
            if (ch != EOF && isspace(ch)) ungetc(ch, f);
            if (dst) dst[i] = '\0';
            if (!suppress) matched++;
        } else if (conv == 'd' || conv == 'i' || conv == 'u' || conv == 'x' || conv == 'X' || conv == 'o') {
            int base = (conv == 'x' || conv == 'X') ? 16 : (conv == 'o' ? 8 : (conv == 'i' ? 0 : 10));
            int neg = 0, any = 0;
            unsigned long long val = 0;
            int cnt = 0;
            if (ch == '-' || ch == '+') {
                neg = (ch == '-');
                cnt++;
                ch = (width && cnt >= width) ? EOF : fgetc(f);
            }
            if (base == 0) {
                if (ch == '0') {
                    any = 1; cnt++;
                    ch = (width && cnt >= width) ? EOF : fgetc(f);
                    if (ch == 'x' || ch == 'X') {
                        base = 16; cnt++;
                        ch = (width && cnt >= width) ? EOF : fgetc(f);
                    } else {
                        base = 8;
                    }
                } else {
                    base = 10;
                }
            }
            while (ch != EOF) {
                int d = -1;
                if (ch >= '0' && ch <= '9') d = ch - '0';
                else if (ch >= 'a' && ch <= 'f') d = ch - 'a' + 10;
                else if (ch >= 'A' && ch <= 'F') d = ch - 'A' + 10;
                if (d < 0 || d >= base) { ungetc(ch, f); break; }
                val = val * (unsigned long long)base + (unsigned long long)d;
                any = 1; cnt++;
                if (width && cnt >= width) break;
                ch = fgetc(f);
            }
            if (!any) break;
            if (!suppress) {
                if (conv == 'd' || conv == 'i') {
                    long long sval = neg ? -(long long)val : (long long)val;
                    if (longs >= 2) *va_arg(ap, long long *) = sval;
                    else if (longs == 1) *va_arg(ap, long *) = (long)sval;
                    else *va_arg(ap, int *) = (int)sval;
                } else {
                    unsigned long long uval = neg ? (0ULL - val) : val;
                    if (longs >= 2) *va_arg(ap, unsigned long long *) = uval;
                    else if (longs == 1) *va_arg(ap, unsigned long *) = (unsigned long)uval;
                    else *va_arg(ap, unsigned int *) = (unsigned int)uval;
                }
                matched++;
            }
        } else {
            ungetc(ch, f);
            break;
        }
    }
    return matched;
}
