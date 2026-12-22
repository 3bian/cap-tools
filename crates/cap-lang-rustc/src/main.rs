// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

fn main() {
    let mut system = System::new();
    let status = system.run_tool(cap_lang_rustc::program::run);
    system.exit(status);
}
