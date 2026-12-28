// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#pragma once

#include <cdefs.h>

__BEGIN_DECLS

static const int TestEnabled_ccompile = 1;
static const int TestEnabled_extra_compiles = 1;
static const int TestEnabled_preflight = 1;
__cheri_compartment("debug_cxx_test") int test_debug_cxx();
__cheri_compartment("debug_c_test") int test_debug_c();
__cheri_compartment("mmio_test") int test_mmio();
__cheri_compartment("unwind_cleanup_test") int test_unwind_cleanup();
__cheri_compartment("softfloat_test") int test_softfloat();
__cheri_compartment("stdio_test") int test_stdio();
__cheri_compartment("static_sealing_test") int test_static_sealing();
__cheri_compartment("crash_recovery_test") int test_crash_recovery();
__cheri_compartment("compartment_calls_test") int test_compartment_calls();
__cheri_compartment("check_pointer_test") int test_check_pointer();
__cheri_compartment("misc_test") int test_misc();
__cheri_compartment("stack_test") int test_stack();
__cheri_compartment("thread_pool_test") int test_thread_pool();
int test_global_constructors();
__cheri_compartment("queue_test") int test_queue();
__cheri_compartment("futex_test") int test_futex();
__cheri_compartment("locks_test") int test_locks();
__cheri_compartment("list_test") int test_list();
__cheri_compartment("eventgroup_test") int test_eventgroup();
__cheri_compartment("multiwaiter_test") int test_multiwaiter();
__cheri_compartment("allocator_test") int test_allocator();
__cheri_compartment("rust_test") int test_rust();
__cheri_compartment("bitpacks_test") int test_bitpacks();
__cheri_compartment("time_test") int test_time();

__END_DECLS
