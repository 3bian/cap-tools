//! Every kind of item base Rust has.
#![allow(dead_code)]

use core::mem;
use core::option::Option as Maybe;
use core::cmp::{Ordering, max as larger};

pub const LIMIT: usize = 4;
static TABLE: [u8; 4] = [1, 2, 3, 4];
static mut COUNTER: u32 = 0;
pub(crate) type Pair = (u32, u64);

mod inner {
    pub fn helper() -> u32 {
        7
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct Point {
    pub x: i32,
    /// The second coordinate.
    y: i32,
}

pub struct Wrapper(pub u32, u8);

pub struct Unit;

pub struct View<'a> {
    pub bytes: &'a [u8],
    pub next: Option<&'a mut u8>,
}

#[derive(Clone, Copy)]
#[repr(u8)]
pub enum Colour {
    Red = 1,
    Green,
    Blue = 7,
}

pub enum Shape {
    Empty,
    Circle(u32),
    Rect { w: u32, h: u32 },
}

impl Point {
    pub const ORIGIN: Point = Point { x: 0, y: 0 };

    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    pub fn sum(&self) -> i32 {
        self.x + self.y
    }

    pub fn move_by(&mut self, dx: i32) {
        self.x += dx;
    }

    pub fn into_pair(self) -> (i32, i32) {
        (self.x, self.y)
    }

    pub unsafe fn raw(p: *const Point) -> i32 {
        unsafe { (*p).x }
    }
}

impl<'a> View<'a> {
    pub fn first<'b>(&'b self) -> &'b u8 {
        &self.bytes[0]
    }
}

unsafe extern "C" {
    pub fn abs(input: i32) -> i32;
}

pub fn apply(f: fn(u32) -> u32, mut x: u32, _: u8) -> u32 {
    x = f(x);
    x
}

pub fn stop() -> ! {
    loop {}
}

pub fn order(a: u32, b: u32) -> Ordering {
    let _ = mem::align_of_val(&a);
    let _: Option<u32> = None;
    let _ = larger(a, b);
    a.cmp(&b)
}

pub fn tick() -> u32 {
    unsafe {
        COUNTER += 1;
        COUNTER
    }
}

pub fn table(i: usize) -> u8 {
    TABLE[i % LIMIT] + inner::helper() as u8
}
