// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

	run_timed("All tests", []() {
		run_timed("Debug helpers (C++)", []() { return test_debug_cxx(); });
		run_timed("Debug helpers (C)", []() { return test_debug_c(); });
		run_timed("MMIO", []() { return test_mmio(); });
		run_timed("Unwind cleanup", []() { return test_unwind_cleanup(); });
		run_timed("softfloat", []() { return test_softfloat(); });
		run_timed("stdio", []() { return test_stdio(); });
		run_timed("Static sealing", []() { return test_static_sealing(); });
		run_timed("Crash recovery", []() { return test_crash_recovery(); });
		run_timed("compartment_calls", []() { return test_compartment_calls(); });
		run_timed("check_pointer", []() { return test_check_pointer(); });
		run_timed("misc", []() { return test_misc(); });
		run_timed("Switcher stack handling", []() { return test_stack(); });
		run_timed("Thread pool", []() { return test_thread_pool(); });
		run_timed("global_constructors", []() { return test_global_constructors(); });
		run_timed("Queue", []() { return test_queue(); });
		run_timed("Futex", []() { return test_futex(); });
		run_timed("Locks", []() { return test_locks(); });
		run_timed("List", []() { return test_list(); });
		run_timed("Event groups", []() { return test_eventgroup(); });
		run_timed("Multiwaiter", []() { return test_multiwaiter(); });
		run_timed("Allocator", []() { return test_allocator(); });
		run_timed("Rust", []() { return test_rust(); });
		run_timed("bitpacks", []() { return test_bitpacks(); });
		run_timed("time", []() { return test_time(); });
	});
