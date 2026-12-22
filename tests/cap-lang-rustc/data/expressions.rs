//! Statements, expressions and patterns.
#![allow(dead_code, unused_variables, unused_mut, unused_assignments)]

pub struct Pair {
    pub a: u32,
    pub b: u32,
}

pub enum Token {
    Word(u32, u32),
    Mark { at: u32 },
    End,
}

static BYTES: &[u8] = include_bytes!("even.rs");

pub fn arithmetic(a: u32, b: u32, s: i32) -> u32 {
    let c = a + b * 2 - a / 3 % 5;
    let d = (a << 2) >> 1 & b | a ^ 3;
    let e = -s;
    let f = -5i32;
    let mut g = c;
    g += 1;
    g -= 1;
    g *= 2;
    g /= 2;
    g %= 7;
    g &= 3;
    g |= 4;
    g ^= 1;
    g <<= 1;
    g >>= 1;
    let h = !a;
    let ok = a == b || a != b && a < b || a > b && a <= b || a >= b;
    let k = s as u32 + e as u32 + f as u32;
    if ok && !(a > 0) { c } else { d + g + h + k }
}

pub fn places(p: &mut Pair, xs: &mut [u32; 4], t: (u32, u64)) -> u64 {
    p.a = xs[0];
    xs[1] = p.b;
    let r = &p.a;
    let m = &mut xs[2];
    *m = *r;
    let s = &xs[1..3];
    let all = &xs[..];
    let tail = &xs[2..];
    let head = &xs[..2];
    let incl = &xs[0..=1];
    let first = t.0;
    t.1 + first as u64 + s.len() as u64
}

pub fn literals() -> (u8, char, bool, u64) {
    let bytes = b"a\"b\n";
    let text = "tab\there \u{e9}";
    let byte = b'\'';
    let ch = 'x';
    let hex = 0xff_u64 + 0o17 + 0b1010 + 1_000;
    let unit = ();
    let arr = [1, 2, 3];
    let rep = [0u8; 16];
    let tup = (1, 2);
    let one = (1,);
    (byte + bytes[0] + rep[0], ch, false, hex + BYTES.len() as u64)
}

pub fn control(n: u32, o: Option<u32>, r: Result<u32, u32>) -> Result<u32, u32> {
    let v = r?;
    let mut i = 0;
    while i < n {
        i += 1;
        if i == 3 {
            continue;
        } else if i == 5 {
            break;
        }
    }
    let w = loop {
        break 9;
    };
    if let Some(x) = o {
        return Ok(x);
    }
    let mut q = o;
    while let Some(x) = q {
        q = None;
    }
    if let Some(x) = o && x > 2 && let Ok(y) = r {
        return Ok(x + y);
    }
    let p = Pair { a: 1, b: v };
    let Pair { a, .. } = p;
    if p.a == (Pair { a: 0, b: 0 }).a {
        return Err(a);
    }
    match o {
        Some(0) | None => Ok(w),
        Some(1..=9) => Ok(1),
        Some(x) if x > 100 => {
            Ok(x)
        }
        Some(_) => Err(0),
    }
}

pub fn patterns(t: Token, b: u8) -> u32 {
    let (x, mut y) = (1u32, 2u32);
    y += x;
    let k = match b {
        b'a'..=b'z' => 1,
        b'0' | b'1' => 2,
        _ => 3,
    };
    match t {
        Token::Word(a, ..) => a + y + k,
        Token::Mark { at: position } => position,
        Token::End => 0,
    }
}

pub fn calls(p: &Pair) -> Option<u32> {
    let n = p.a.max(p.b).checked_add(1)?;
    let raw = &raw const p.a;
    let v = unsafe { *raw };
    match Some(n) {
        Some(m) => Some(m),
        None => None,
    }
    .map(Some)?
}

pub fn references(x: &&u8, y: &&mut u8) -> u8 {
    let &&a = x;
    match y {
        &&mut b => a + b,
    }
}
