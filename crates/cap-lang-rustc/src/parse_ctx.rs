// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy)]
pub struct ParseCtx {
    pub drop_impl: bool,
    pub in_condition: bool,
    pub in_meta: bool,
    pub in_result: bool,
    pub in_trait: bool,
    pub in_trait_impl: bool,
    pub no_struct: bool,
    pub struct_fields: bool,
}

impl ParseCtx {
    pub fn bracketed(self) -> ParseCtx {
        let mut c = self;
        c.no_struct = false;
        c.in_condition = false;
        c
    }

    pub fn condition(self) -> ParseCtx {
        let mut c = self;
        c.no_struct = true;
        c.in_condition = true;
        c
    }

    pub fn new() -> ParseCtx {
        ParseCtx {
            drop_impl: false,
            in_condition: false,
            in_meta: false,
            in_result: false,
            in_trait: false,
            in_trait_impl: false,
            no_struct: false,
            struct_fields: false,
        }
    }

    pub fn scrutinee(self) -> ParseCtx {
        let mut c = self;
        c.no_struct = true;
        c
    }

    pub fn with_drop_impl(self, drop_impl: bool) -> ParseCtx {
        let mut c = self;
        c.drop_impl = drop_impl;
        c
    }

    pub fn with_in_meta(self, in_meta: bool) -> ParseCtx {
        let mut c = self;
        c.in_meta = in_meta;
        c
    }

    pub fn with_in_result(self, in_result: bool) -> ParseCtx {
        let mut c = self;
        c.in_result = in_result;
        c
    }

    pub fn with_in_trait(self, in_trait: bool) -> ParseCtx {
        let mut c = self;
        c.in_trait = in_trait;
        c
    }

    pub fn with_in_trait_impl(self, in_trait_impl: bool) -> ParseCtx {
        let mut c = self;
        c.in_trait_impl = in_trait_impl;
        c
    }

    pub fn with_struct_fields(self, struct_fields: bool) -> ParseCtx {
        let mut c = self;
        c.struct_fields = struct_fields;
        c
    }
}
