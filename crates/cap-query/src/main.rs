// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

fn main() {
    let mut system = System::new();
    let status = cap_query::program::run(&mut system);
    system.exit(status);
}
