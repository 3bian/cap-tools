// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Place {
    After,
    Before,
    FirstIn,
    LastIn,
}

impl Place {
    pub fn parse(word: &[u8]) -> Option<Place> {
        match word {
            b":after" => Some(Place::After),
            b":before" => Some(Place::Before),
            b":first-in" => Some(Place::FirstIn),
            b":last-in" => Some(Place::LastIn),
            _ => None,
        }
    }
}
