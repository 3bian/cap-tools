// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_compat::tool::Tool;

fn main() {
    let mut system = System::new();
    let status = cap_compat::program::run_tool(&mut system, Tool::Rustc);
    system.exit(status);
}
