// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod refusal;

pub use crate::emit::decimal::refusal::Refusal;

const LIMBS: usize = 640;

#[derive(Clone, Copy)]
struct Big {
    limbs: [u32; LIMBS],
    used: usize,
}

impl Big {
    fn bits(&self) -> u64 {
        if self.used == 0 {
            return 0;
        }
        let top = self.limbs[self.used - 1];
        (self.used as u64 - 1) * 32 + (32 - top.leading_zeros() as u64)
    }

    fn compare(&self, other: &Big) -> i32 {
        if self.used != other.used {
            return if self.used > other.used { 1 } else { -1 };
        }
        let mut i = self.used;
        while i > 0 {
            i -= 1;
            if self.limbs[i] != other.limbs[i] {
                return if self.limbs[i] > other.limbs[i] {
                    1
                } else {
                    -1
                };
            }
        }
        0
    }

    fn is_zero(&self) -> bool {
        self.used == 0
    }

    fn mul_add(&mut self, m: u32, a: u32) -> bool {
        let mut carry = a as u64;
        let mut i = 0;
        while i < self.used {
            let x = self.limbs[i] as u64 * m as u64 + carry;
            self.limbs[i] = x as u32;
            carry = x >> 32;
            i += 1;
        }
        if carry != 0 {
            if self.used == LIMBS {
                return false;
            }
            self.limbs[self.used] = carry as u32;
            self.used += 1;
        }
        true
    }

    fn shift_left(&mut self, n: u64) -> bool {
        if self.used == 0 {
            return true;
        }
        if self.bits() + n > (LIMBS as u64) * 32 {
            return false;
        }
        let words = (n / 32) as usize;
        let bits = (n % 32) as u32;
        let mut i = self.used + words + 1;
        if i > LIMBS {
            i = LIMBS;
        }
        while i > 0 {
            i -= 1;
            let mut v: u32 = 0;
            if i >= words {
                let src = i - words;
                if src < self.used {
                    v = self.limbs[src] << bits;
                }
                if bits > 0 && src >= 1 && src - 1 < self.used {
                    v |= self.limbs[src - 1] >> (32 - bits);
                }
            }
            self.limbs[i] = v;
        }
        self.used = if self.used + words + 1 > LIMBS {
            LIMBS
        } else {
            self.used + words + 1
        };
        self.trim();
        true
    }

    fn small(v: u32) -> Big {
        let mut b = Big::zero();
        if v != 0 {
            b.limbs[0] = v;
            b.used = 1;
        }
        b
    }

    fn subtract(&mut self, other: &Big) {
        let mut borrow = 0i64;
        let mut i = 0;
        while i < self.used {
            let o = if i < other.used {
                other.limbs[i] as i64
            } else {
                0
            };
            let mut x = self.limbs[i] as i64 - o - borrow;
            borrow = 0;
            if x < 0 {
                x += 1i64 << 32;
                borrow = 1;
            }
            self.limbs[i] = x as u32;
            i += 1;
        }
        self.trim();
    }

    fn trim(&mut self) {
        while self.used > 0 && self.limbs[self.used - 1] == 0 {
            self.used -= 1;
        }
    }

    fn zero() -> Big {
        Big {
            limbs: [0; LIMBS],
            used: 0,
        }
    }
}

pub fn bits(text: &[u8], double: bool) -> Result<u64, Refusal> {
    let (precision, emin, emax, width): (u32, i64, i64, u32) = if double {
        (53, -1022, 1023, 64)
    } else {
        (24, -126, 127, 32)
    };
    let mut i = 0;
    let mut negative = false;
    if i < text.len() && (text[i] == b'+' || text[i] == b'-') {
        negative = text[i] == b'-';
        i += 1;
    }
    let mut digits = Big::zero();
    let mut exponent: i64 = 0;
    let mut significant = 0u32;
    let mut point = false;
    let mut any = false;
    while i < text.len() && (text[i].is_ascii_digit() || (text[i] == b'.' && !point)) {
        if text[i] == b'.' {
            point = true;
        } else {
            any = true;
            let d = (text[i] - b'0') as u32;
            if d != 0 || significant > 0 {
                significant += 1;
                if !digits.mul_add(10, d) {
                    return Err(Refusal::Form);
                }
            }
            if point {
                exponent -= 1;
            }
        }
        i += 1;
    }
    if !any {
        return Err(Refusal::Form);
    }
    if i < text.len() && (text[i] == b'e' || text[i] == b'E') {
        i += 1;
        let mut minus = false;
        if i < text.len() && (text[i] == b'+' || text[i] == b'-') {
            minus = text[i] == b'-';
            i += 1;
        }
        let mut e: i64 = 0;
        let start = i;
        while i < text.len() && text[i].is_ascii_digit() {
            if e < 1_000_000 {
                e = e * 10 + (text[i] - b'0') as i64;
            }
            i += 1;
        }
        if i == start {
            return Err(Refusal::Form);
        }
        exponent += if minus { -e } else { e };
    }
    if i != text.len() {
        return Err(Refusal::Form);
    }
    let sign = if negative { 1u64 << (width - 1) } else { 0 };
    if digits.is_zero() {
        return Ok(sign);
    }
    let magnitude = significant as i64 + exponent;
    if magnitude > emax / 3 + 2 {
        return Err(Refusal::Overflow);
    }
    if magnitude < -(emax / 3 + 30 + precision as i64 / 3) {
        return Ok(sign);
    }
    let mut num = digits;
    let mut den = Big::small(1);
    let mut k = if exponent < 0 { -exponent } else { exponent };
    while k > 0 {
        let step = if k >= 9 { 9 } else { k };
        let mut p = 1u32;
        let mut s = 0;
        while s < step {
            p *= 10;
            s += 1;
        }
        let ok = if exponent < 0 {
            den.mul_add(p, 0)
        } else {
            num.mul_add(p, 0)
        };
        if !ok {
            return Err(Refusal::Form);
        }
        k -= step;
    }
    let lowest = emin - (precision as i64 - 1);
    let mut e = num.bits() as i64 - den.bits() as i64 - precision as i64 + 1;
    if e < lowest {
        e = lowest;
    }
    let mut tries = 0;
    loop {
        tries += 1;
        if tries > 4 {
            return Err(Refusal::Form);
        }
        let mut n = num;
        let mut d = den;
        let ok = if e < 0 {
            n.shift_left((-e) as u64)
        } else {
            d.shift_left(e as u64)
        };
        if !ok {
            return Err(Refusal::Form);
        }
        let mut q: u64 = 0;
        let mut bit = precision as i64 + 1;
        while bit >= 0 {
            let mut shifted = d;
            if !shifted.shift_left(bit as u64) {
                return Err(Refusal::Form);
            }
            if n.compare(&shifted) >= 0 {
                n.subtract(&shifted);
                q |= 1u64 << bit;
            }
            bit -= 1;
        }
        if q >= 1u64 << precision {
            e += 1;
            continue;
        }
        if q < 1u64 << (precision - 1) && e > lowest {
            e -= 1;
            continue;
        }
        let mut twice = n;
        if !twice.shift_left(1) {
            return Err(Refusal::Form);
        }
        let c = twice.compare(&d);
        if c > 0 || (c == 0 && q & 1 == 1) {
            q += 1;
            if q == 1u64 << precision {
                q >>= 1;
                e += 1;
            }
        }
        if e + precision as i64 - 1 > emax {
            return Err(Refusal::Overflow);
        }
        let fraction_bits = precision - 1;
        let fraction = q & ((1u64 << fraction_bits) - 1);
        let field = if q < 1u64 << fraction_bits {
            0
        } else {
            (e + fraction_bits as i64 + (emax)) as u64
        };
        return Ok(sign | (field << fraction_bits) | fraction);
    }
}

pub(crate) fn bits128(text: &[u8]) -> Result<u128, Refusal> {
    let precision: u32 = 113;
    let emin: i64 = -16382;
    let emax: i64 = 16383;
    let mut i = 0;
    let mut negative = false;
    if i < text.len() && (text[i] == b'+' || text[i] == b'-') {
        negative = text[i] == b'-';
        i += 1;
    }
    let mut digits = Big::zero();
    let mut exponent: i64 = 0;
    let mut significant = 0u32;
    let mut point = false;
    let mut any = false;
    while i < text.len() && (text[i].is_ascii_digit() || (text[i] == b'.' && !point)) {
        if text[i] == b'.' {
            point = true;
        } else {
            any = true;
            let d = (text[i] - b'0') as u32;
            if d != 0 || significant > 0 {
                significant += 1;
                if !digits.mul_add(10, d) {
                    return Err(Refusal::Form);
                }
            }
            if point {
                exponent -= 1;
            }
        }
        i += 1;
    }
    if !any {
        return Err(Refusal::Form);
    }
    if i < text.len() && (text[i] == b'e' || text[i] == b'E') {
        i += 1;
        let mut minus = false;
        if i < text.len() && (text[i] == b'+' || text[i] == b'-') {
            minus = text[i] == b'-';
            i += 1;
        }
        let mut e: i64 = 0;
        let start = i;
        while i < text.len() && text[i].is_ascii_digit() {
            if e < 1_000_000 {
                e = e * 10 + (text[i] - b'0') as i64;
            }
            i += 1;
        }
        if i == start {
            return Err(Refusal::Form);
        }
        exponent += if minus { -e } else { e };
    }
    if i != text.len() {
        return Err(Refusal::Form);
    }
    let sign = if negative { 1u128 << 127 } else { 0 };
    if digits.is_zero() {
        return Ok(sign);
    }
    let magnitude = significant as i64 + exponent;
    if magnitude > 4934 {
        return Err(Refusal::Overflow);
    }
    if magnitude < -4967 {
        return Ok(sign);
    }
    let mut num = digits;
    let mut den = Big::small(1);
    let mut k = if exponent < 0 { -exponent } else { exponent };
    while k > 0 {
        let step = if k >= 9 { 9 } else { k };
        let mut p = 1u32;
        let mut s = 0;
        while s < step {
            p *= 10;
            s += 1;
        }
        let ok = if exponent < 0 {
            den.mul_add(p, 0)
        } else {
            num.mul_add(p, 0)
        };
        if !ok {
            return Err(Refusal::Form);
        }
        k -= step;
    }
    let lowest = emin - (precision as i64 - 1);
    let mut e = num.bits() as i64 - den.bits() as i64 - precision as i64 + 1;
    if e < lowest {
        e = lowest;
    }
    let mut tries = 0;
    loop {
        tries += 1;
        if tries > 4 {
            return Err(Refusal::Form);
        }
        let mut n = num;
        let mut d = den;
        let ok = if e < 0 {
            n.shift_left((-e) as u64)
        } else {
            d.shift_left(e as u64)
        };
        if !ok {
            return Err(Refusal::Form);
        }
        let mut q: u128 = 0;
        let mut bit = precision as i64 + 1;
        while bit >= 0 {
            let mut shifted = d;
            if !shifted.shift_left(bit as u64) {
                return Err(Refusal::Form);
            }
            if n.compare(&shifted) >= 0 {
                n.subtract(&shifted);
                q |= 1u128 << bit;
            }
            bit -= 1;
        }
        if q >= 1u128 << precision {
            e += 1;
            continue;
        }
        if q < 1u128 << (precision - 1) && e > lowest {
            e -= 1;
            continue;
        }
        let mut twice = n;
        if !twice.shift_left(1) {
            return Err(Refusal::Form);
        }
        let c = twice.compare(&d);
        if c > 0 || (c == 0 && q & 1 == 1) {
            q += 1;
            if q == 1u128 << precision {
                q >>= 1;
                e += 1;
            }
        }
        if e + precision as i64 - 1 > emax {
            return Err(Refusal::Overflow);
        }
        let fraction_bits = precision - 1;
        let fraction = q & ((1u128 << fraction_bits) - 1);
        let field = if q < 1u128 << fraction_bits {
            0
        } else {
            (e + fraction_bits as i64 + emax) as u128
        };
        return Ok(sign | (field << fraction_bits) | fraction);
    }
}

#[allow(dead_code)]
pub(crate) fn f64_to_f128_bits(b: u64) -> u128 {
    let sign = (b >> 63) & 1;
    let exp64 = (b >> 52) & 0x7ff;
    let frac64 = b & 0x000f_ffff_ffff_ffff;
    let (hi, lo): (u64, u64) = if exp64 == 0 {
        if frac64 == 0 {
            (sign << 63, 0)
        } else {
            let mut f = frac64;
            let mut e: u64 = 16383 - 1022;
            while (f & (1u64 << 52)) == 0 {
                f <<= 1;
                e -= 1;
            }
            let f52 = f & 0x000f_ffff_ffff_ffff;
            ((sign << 63) | (e << 48) | (f52 >> 4), (f52 & 0xf) << 60)
        }
    } else if exp64 == 0x7ff {
        (
            (sign << 63) | (0x7fffu64 << 48) | (frac64 >> 4),
            (frac64 & 0xf) << 60,
        )
    } else {
        let exp128 = exp64 + (16383 - 1023);
        (
            (sign << 63) | (exp128 << 48) | (frac64 >> 4),
            (frac64 & 0xf) << 60,
        )
    };
    ((hi as u128) << 64) | (lo as u128)
}
