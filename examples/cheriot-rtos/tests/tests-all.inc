// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

	run_timed("All tests", []() {
		run_timed("Debug helpers (C++)", test_debug_cxx);
		run_timed("Debug helpers (C)", test_debug_c);
		run_timed("MMIO", test_mmio);
		run_timed("Unwind cleanup", test_unwind_cleanup);
		run_timed("softfloat", test_softfloat);
		run_timed("stdio", test_stdio);
		run_timed("Static sealing", test_static_sealing);
		run_timed("Crash recovery", test_crash_recovery);
		run_timed("compartment_calls", test_compartment_calls);
		run_timed("check_pointer", test_check_pointer);
		run_timed("misc", test_misc);
		run_timed("Switcher stack handling", test_stack);
		run_timed("Thread pool", test_thread_pool);
		run_timed("global_constructors", test_global_constructors);
		run_timed("Queue", test_queue);
		run_timed("Futex", test_futex);
		run_timed("Locks", test_locks);
		run_timed("List", test_list);
		run_timed("Event groups", test_eventgroup);
		run_timed("Multiwaiter", test_multiwaiter);
		run_timed("Allocator", test_allocator);
		run_timed("Rust", test_rust);
		run_timed("bitpacks", test_bitpacks);
		run_timed("time", test_time);
	});
