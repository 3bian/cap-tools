// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#ifndef _CAP_CHERI_INIT_GLOBALS_BW_H
#define _CAP_CHERI_INIT_GLOBALS_BW_H

#include <stdint.h>
#include <stddef.h>

struct capreloc {
	uint64_t capability_location;
	uint64_t object;
	uint64_t offset;
	uint64_t size;
	uint64_t permissions;
};

extern const struct capreloc __start___cap_relocs[] __attribute__((weak));
extern const struct capreloc __stop___cap_relocs[] __attribute__((weak));

static inline void cheri_init_globals_3(void *data_cap, void *code_cap, void *rodata_cap)
{
	size_t start_addr = __builtin_cheri_address_get(__start___cap_relocs);
	size_t stop_addr = __builtin_cheri_address_get(__stop___cap_relocs);
	const struct capreloc *start = (const struct capreloc *)__builtin_cheri_address_set(
		rodata_cap, start_addr);
	const struct capreloc *stop = (const struct capreloc *)__builtin_cheri_address_set(
		rodata_cap, stop_addr);
	const uint64_t fn_flag = (uint64_t)1 << 63;
	const uint64_t ro_flag = (uint64_t)1 << 62;

	for (const struct capreloc *r = start; r < stop; r++) {
		int is_fn = (r->permissions & fn_flag) != 0;
		void *src;
		if (is_fn) {
			src = code_cap;
		} else if ((r->permissions & ro_flag) != 0) {
			src = __builtin_cheri_perms_and(rodata_cap, ~((size_t)0x1));
		} else {
			src = data_cap;
		}
		void *cap = __builtin_cheri_address_set(src, (size_t)r->object);
		if (!is_fn && r->size != 0) {
			cap = __builtin_cheri_bounds_set(cap, (size_t)r->size);
		}
		cap = __builtin_cheri_address_set(cap, (size_t)(r->object + r->offset));
		void **dest = (void **)__builtin_cheri_address_set(
			data_cap, (size_t)r->capability_location);
		*dest = cap;
	}
}

#endif
