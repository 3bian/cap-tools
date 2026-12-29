// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct InitCtx {
    pub copying: bool,
    pub direct: bool,
    pub initialized: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ParseCtx {
    pub entering_fn_body: bool,
    pub in_stmt_expr: u32,
    pub in_union: bool,
    pub param_depth: u32,
}

impl ParseCtx {
    pub fn enter_param(self) -> ParseCtx {
        let mut next = self;
        next.param_depth += 1;
        next
    }

    pub fn enter_stmt_expr(self) -> ParseCtx {
        let mut next = self;
        next.entering_fn_body = false;
        next.in_stmt_expr += 1;
        next
    }

    pub fn new() -> ParseCtx {
        ParseCtx {
            entering_fn_body: false,
            in_stmt_expr: 0,
            in_union: false,
            param_depth: 0,
        }
    }

    pub fn with_entering_fn_body(self, entering: bool) -> ParseCtx {
        let mut next = self;
        next.entering_fn_body = entering;
        next
    }

    pub fn with_union(self, in_union: bool) -> ParseCtx {
        let mut next = self;
        next.in_union = in_union;
        next
    }
}
