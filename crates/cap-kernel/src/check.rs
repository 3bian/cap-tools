// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod context;
pub mod reject;
pub mod stats;

pub use crate::check::context::Context;
pub use crate::check::reject::Reject;
pub use crate::check::stats::Stats;
use crate::expr::{is_delim, parse_i128, skip_ws};

pub const MAX_DEPTH: usize = 64;

pub const MAX_HYPS: usize = 128;

pub fn check_theorem_form(ctx: &mut Context, src: &[u8], pos: &mut usize) -> Result<(), Reject> {
    ctx.clear();
    let _name = read_token(src, pos).ok_or(Reject::Syntax)?;
    let mut goal: Option<u16> = None;
    let mut proof_start: usize = 0;
    let mut proof_end: usize = 0;
    let mut has_proof = false;

    loop {
        skip_ws(src, pos);
        if *pos >= src.len() {
            return Err(Reject::Syntax);
        }
        if src[*pos] == b')' {
            *pos += 1;
            break;
        }
        let key = read_token(src, pos).ok_or(Reject::Syntax)?;
        if key == b":hyps" {
            skip_ws(src, pos);
            if *pos >= src.len() || src[*pos] != b'[' {
                return Err(Reject::Syntax);
            }
            *pos += 1;
            loop {
                skip_ws(src, pos);
                if *pos >= src.len() {
                    return Err(Reject::Syntax);
                }
                if src[*pos] == b']' {
                    *pos += 1;
                    break;
                }
                let h = ctx.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
                ctx.push_hyp(h)?;
            }
        } else if key == b":goal" {
            let g = ctx.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
            goal = Some(g);
        } else if key == b":deps" {
            skip_ws(src, pos);
            crate::expr::skip_sexpr(src, pos).ok_or(Reject::Syntax)?;
        } else if key == b":proof" {
            skip_ws(src, pos);
            proof_start = *pos;
            crate::expr::skip_sexpr(src, pos).ok_or(Reject::Syntax)?;
            proof_end = *pos;
            has_proof = true;
        } else {
            return Err(Reject::Syntax);
        }
    }

    let g = goal.ok_or(Reject::Syntax)?;
    if !has_proof {
        return Err(Reject::Syntax);
    }
    ctx.verify(g, &src[proof_start..proof_end])
}

pub fn expect_close(src: &[u8], pos: &mut usize) -> Result<(), Reject> {
    skip_ws(src, pos);
    if *pos >= src.len() || src[*pos] != b')' {
        return Err(Reject::Syntax);
    }
    *pos += 1;
    Ok(())
}

pub fn parse_usize(tok: &[u8]) -> Option<usize> {
    let v = parse_i128(tok)?;
    if v < 0 || v > usize::MAX as i128 {
        return None;
    }
    Some(v as usize)
}

pub fn read_token<'a>(src: &'a [u8], pos: &mut usize) -> Option<&'a [u8]> {
    skip_ws(src, pos);
    let start = *pos;
    while *pos < src.len() && !is_delim(src[*pos]) {
        *pos += 1;
    }
    if *pos == start {
        return None;
    }
    Some(&src[start..*pos])
}
