// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

struct Point {
    x: i32,
    y: i32,
}

struct Meters(u32);

struct Marker;

fn shifted(p: Point, by: i32) -> Point {
    let q: Point = Point { x: (p.x + by), y: p.y };
    let m: Meters = Meters(3);
    let _: Marker = Marker;
    let mut r: Point = q;
    r.y = (r.y + (m.0 as i32));
    r
}

fn origin_sum() -> i32 {
    let p: Point = Point { x: 0, y: 0 };
    let Point { x: x, y: y, .. }: Point = p;
    (x + y)
}
