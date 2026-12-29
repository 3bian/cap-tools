// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod bv_atoms;
pub mod cmp_op;
pub mod const_val;
pub mod dir;
#[allow(clippy::module_inception)]
pub mod expr;
pub mod exprs;
pub mod lin_expr;
pub mod lin_ineq;
pub mod var_name;

pub use crate::expr::bv_atoms::BvAtoms;
pub use crate::expr::cmp_op::CmpOp;
pub use crate::expr::const_val::ConstVal;
pub use crate::expr::dir::Dir;
pub use crate::expr::expr::Expr;
pub use crate::expr::exprs::Exprs;
pub use crate::expr::lin_expr::LinExpr;
pub use crate::expr::lin_ineq::LinIneq;
pub use crate::expr::var_name::VarName;

pub const MAX_BV_ATOMS: usize = 16;

pub const MAX_EXPRS: usize = 1024;

pub const MAX_LIN_COLS: usize = MAX_VARS + MAX_BV_ATOMS;

pub const MAX_NAME: usize = 48;

pub const MAX_VARS: usize = 64;

pub const NO_EXPR: u16 = u16::MAX;

pub fn is_delim(b: u8) -> bool {
    b == b' '
        || b == b'\t'
        || b == b'\r'
        || b == b'\n'
        || b == b','
        || b == b'('
        || b == b')'
        || b == b'['
        || b == b']'
        || b == b'{'
        || b == b'}'
        || b == b';'
        || b == b'"'
}

pub fn parse_i128(tok: &[u8]) -> Option<i128> {
    if tok.is_empty() {
        return None;
    }
    let mut i = 0;
    let neg = if tok[0] == b'-' {
        i = 1;
        true
    } else if tok[0] == b'+' {
        i = 1;
        false
    } else {
        false
    };
    if i >= tok.len() {
        return None;
    }
    let mut radix: u128 = 10;
    if i + 2 <= tok.len() && tok[i] == b'0' && (tok[i + 1] == b'x' || tok[i + 1] == b'X') {
        radix = 16;
        i += 2;
        if i >= tok.len() {
            return None;
        }
    }
    let mut val: u128 = 0;
    let mut digits = 0usize;
    while i < tok.len() {
        let b = tok[i];
        if b == b'_' {
            i += 1;
            continue;
        }
        let d = if b >= b'0' && b <= b'9' {
            (b - b'0') as u128
        } else if radix == 16 && b >= b'a' && b <= b'f' {
            (10 + b - b'a') as u128
        } else if radix == 16 && b >= b'A' && b <= b'F' {
            (10 + b - b'A') as u128
        } else {
            return None;
        };
        val = val.checked_mul(radix)?.checked_add(d)?;
        digits += 1;
        i += 1;
    }
    if digits == 0 {
        return None;
    }
    if neg {
        let limit = (i128::MAX as u128) + 1;
        if val > limit {
            return None;
        }
        if val == limit {
            Some(i128::MIN)
        } else {
            Some(-(val as i128))
        }
    } else {
        if val > i128::MAX as u128 {
            return None;
        }
        Some(val as i128)
    }
}

pub fn skip_sexpr(src: &[u8], pos: &mut usize) -> Option<()> {
    skip_sexpr_depth(src, pos, 0)
}

fn skip_sexpr_depth(src: &[u8], pos: &mut usize, depth: usize) -> Option<()> {
    if depth >= 128 {
        return None;
    }
    skip_ws(src, pos);
    if *pos >= src.len() {
        return None;
    }
    let b = src[*pos];
    if b == b'(' || b == b'[' || b == b'{' {
        let close = match b {
            b'(' => b')',
            b'[' => b']',
            _ => b'}',
        };
        *pos += 1;
        loop {
            skip_ws(src, pos);
            if *pos >= src.len() {
                return None;
            }
            if src[*pos] == close {
                *pos += 1;
                return Some(());
            }
            skip_sexpr_depth(src, pos, depth + 1)?;
        }
    } else if b == b'"' {
        *pos += 1;
        while *pos < src.len() {
            if src[*pos] == b'\\' && *pos + 1 < src.len() {
                *pos += 2;
            } else if src[*pos] == b'"' {
                *pos += 1;
                return Some(());
            } else {
                *pos += 1;
            }
        }
        None
    } else {
        let start = *pos;
        while *pos < src.len() && !is_delim(src[*pos]) {
            *pos += 1;
        }
        if *pos == start {
            return None;
        }
        Some(())
    }
}

pub fn skip_ws(src: &[u8], pos: &mut usize) {
    while *pos < src.len() {
        let b = src[*pos];
        if b == b' ' || b == b'\t' || b == b'\r' || b == b'\n' || b == b',' {
            *pos += 1;
        } else if b == b';' {
            while *pos < src.len() && src[*pos] != b'\n' {
                *pos += 1;
            }
        } else {
            break;
        }
    }
}

pub fn write_bytes(src: &[u8], out: &mut [u8], pos: &mut usize) -> bool {
    if *pos + src.len() > out.len() {
        return false;
    }
    let mut i = 0;
    while i < src.len() {
        out[*pos] = src[i];
        *pos += 1;
        i += 1;
    }
    true
}

pub fn write_i128(n: i128, out: &mut [u8], pos: &mut usize) -> bool {
    let mut buf = [0u8; 44];
    let mut len = 0usize;
    let mut mag: u128 = if n < 0 {
        if !write_bytes(b"-", out, pos) {
            return false;
        }
        if n == i128::MIN {
            (i128::MAX as u128) + 1
        } else {
            (-n) as u128
        }
    } else {
        n as u128
    };
    if mag == 0 {
        return write_bytes(b"0", out, pos);
    }
    while mag > 0 {
        buf[len] = b'0' + (mag % 10) as u8;
        mag /= 10;
        len += 1;
    }
    while len > 0 {
        len -= 1;
        if *pos >= out.len() {
            return false;
        }
        out[*pos] = buf[len];
        *pos += 1;
    }
    true
}
