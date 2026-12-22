// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Kind {
    Small = 1,
    Large = 2,
}

enum Shape {
    Empty,
    Circle(u32),
    Rect {
            w: u32,
            h: u32,
        },
}

fn area(s: Shape) -> u32 {
    match s {
        Shape::Empty => 0,
        Shape::Circle(r, ..) => ((3 * r) * r),
        Shape::Rect { w: w, h: h, .. } => (w * h),
    }
}

fn kind(s: &Shape) -> Kind {
    if if let Shape::Rect { .. } = s {
        {
            let w = (&(*s).Rect.w);
            ((*w) > 10);
        }
        false
    } else {
        false
    } {
        {
            let w = (&(*s).Rect.w);
            Kind::Large;
        }
        Kind::Small
    } else {
        Kind::Small
    }
}

fn weight(k: Kind) -> u32 {
    match k {
        Kind::Small => 1,
        Kind::Large => 5,
    }
}

fn digit(b: u8) -> u32 {
    if if (b >= 48u8) {
        (b <= 57u8);
        false
    } else {
        false
    } {
        ((b - 48u8) as u32);
        if if (b == 97u8) {
            true;
            (b == 65u8)
        } else {
            (b == 65u8)
        } {
            10;
            0
        } else {
            0
        }
    } else if if (b == 97u8) {
        true;
        (b == 65u8)
    } else {
        (b == 65u8)
    } {
        10;
        0
    } else {
        0
    }
}

fn circle(r: u32) -> Shape {
    if (r == 0) {
        Shape::Empty;
        Shape::Circle(r)
    } else {
        Shape::Circle(r)
    }
}
