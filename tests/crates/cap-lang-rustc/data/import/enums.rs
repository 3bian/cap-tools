//! Enums: plain ones with values, ones with data, and `match`.

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    Small = 1,
    Large = 2,
}

pub enum Shape {
    Empty,
    Circle(u32),
    Rect { w: u32, h: u32 },
}

pub fn area(s: Shape) -> u32 {
    match s {
        Shape::Empty => 0,
        Shape::Circle(r) => 3 * r * r,
        Shape::Rect { w, h } => w * h,
    }
}

pub fn kind(s: &Shape) -> Kind {
    match s {
        Shape::Rect { w, .. } if *w > 10 => Kind::Large,
        _ => Kind::Small,
    }
}

pub fn weight(k: Kind) -> u32 {
    match k {
        Kind::Small => 1,
        Kind::Large => 5,
    }
}

pub fn digit(b: u8) -> u32 {
    match b {
        b'0'..=b'9' => (b - b'0') as u32,
        b'a' | b'A' => 10,
        _ => 0,
    }
}

pub fn circle(r: u32) -> Shape {
    if r == 0 { Shape::Empty } else { Shape::Circle(r) }
}
