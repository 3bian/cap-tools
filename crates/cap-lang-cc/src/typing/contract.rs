// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_infer::text::{Name, Text};

pub struct Contract {
    pub map: Text,
    pub params: [Name; 8],
    pub count: usize,
}
