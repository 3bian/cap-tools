// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

fn main() {
    let mut system = System::new();
    let status = system.run_with_stack(cap_riscv::bridge::STACK, cap_riscv::bridge::main);
    system.exit(status);
}
