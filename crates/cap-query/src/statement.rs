// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::delete::Delete;
use crate::insert::Insert;
use crate::select::Select;
use crate::update::Update;
use crate::view::View;

#[derive(Clone, Copy)]
pub enum Statement {
    Delete(Delete),
    Insert(Insert),
    Select(Select),
    Update(Update),
    View(View),
}
