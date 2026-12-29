// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod item;
pub mod origin;
pub mod shape;
pub mod stop;
pub mod store;

pub use item::Item;
pub use origin::Origin;
pub use shape::Shape;
pub use stop::Stop;
pub use store::Store;

pub const FILES: usize = 128;
pub const ITEMS: usize = 65536;
pub const NONE: u32 = u32::MAX;
pub const PATH: usize = 1024;
pub const TEXT: usize = 1 << 20;
