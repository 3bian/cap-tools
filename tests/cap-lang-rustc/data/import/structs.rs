//! Structs: named, tuple and unit; literals, field access and update.

pub struct Point {
    pub x: i32,
    pub y: i32,
}

pub struct Meters(pub u32);

pub struct Marker;

pub fn shifted(p: Point, by: i32) -> Point {
    let q = Point { x: p.x + by, y: p.y };
    let m = Meters(3);
    let _ = Marker;
    let mut r = q;
    r.y = r.y + m.0 as i32;
    r
}

pub fn origin_sum() -> i32 {
    let p = Point { x: 0, y: 0 };
    let Point { x, y } = p;
    x + y
}
