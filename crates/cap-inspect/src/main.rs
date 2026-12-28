// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

const STACK: usize = 64 << 20;

fn main() {
    let mut system = System::new();
    let status = system.run_with_stack(STACK, cap_inspect::program::run);
    system.exit(status);
}
