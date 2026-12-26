//! Slices, `Option`, `Result` and `?`.

pub fn sum(xs: &[u32]) -> u32 {
    let mut total = 0;
    let mut i = 0;
    while i < xs.len() {
        total = total + xs[i];
        i = i + 1;
    }
    total
}

pub fn find(xs: &[u32], x: u32) -> Option<usize> {
    let mut i = 0;
    while i < xs.len() {
        if xs[i] == x {
            return Some(i);
        }
        i = i + 1;
    }
    None
}

pub fn half(x: u32) -> Result<u32, u32> {
    if x % 2 == 0 { Ok(x / 2) } else { Err(x) }
}

pub fn quarter(x: u32) -> Result<u32, u32> {
    let h = half(x)?;
    half(h)
}

pub fn after(xs: &[u32], x: u32) -> Option<u32> {
    let i = find(xs, x)?;
    if let Some(n) = find(xs, x + 1) && n > i {
        return Some(xs[n]);
    }
    let tail = &xs[i..];
    match tail.first() {
        Some(v) => Some(*v),
        None => None,
    }
}

pub fn drain(mut o: Option<u32>) -> u32 {
    let mut n = 0;
    while let Some(v) = o {
        n = n + v;
        o = if v > 0 { Some(v - 1) } else { None };
    }
    n
}
