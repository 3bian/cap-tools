//! Lifetimes: named ones become regions; elided ones take the region of
//! the parameter Rust's elision rules name.

pub struct View<'a> {
    pub bytes: &'a [u8],
}

pub fn longest<'a>(a: &'a [u8], b: &'a [u8]) -> &'a [u8] {
    if a.len() > b.len() { a } else { b }
}

pub fn first(bytes: &[u8]) -> &u8 {
    &bytes[0]
}

impl<'a> View<'a> {
    pub fn head(&self) -> &[u8] {
        &self.bytes[..1]
    }

    pub fn all(&self) -> &'a [u8] {
        self.bytes
    }
}

pub fn view(bytes: &[u8]) -> View<'_> {
    View { bytes }
}
