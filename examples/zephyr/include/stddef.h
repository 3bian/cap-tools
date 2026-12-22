// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#ifndef _CAP_STDDEF_H
#define _CAP_STDDEF_H

typedef __SIZE_TYPE__ size_t;
typedef __PTRDIFF_TYPE__ ptrdiff_t;
typedef __WCHAR_TYPE__ wchar_t;

#ifndef NULL
#define NULL ((void *)0)
#endif

#ifndef offsetof
#define offsetof(type, member) __builtin_offsetof(type, member)
#endif

typedef struct {
	long long __max_align_ll;
	long double __max_align_ld;
} max_align_t;

#endif
