//! `unsafe`, raw pointers, `const` and `static`, `#[repr(C)]` and
//! `include_bytes!`.

#[repr(C)]
pub struct Header {
    pub magic: u32,
    pub size: u16,
}

pub const LIMIT: usize = 8;

static mut TOTAL: u64 = 0;

static MAGIC: &[u8] = include_bytes!("bytes.bin");

/// # Safety
/// `p` points at a live `Header`.
pub unsafe fn size(p: *const Header) -> u16 {
    unsafe { (*p).size }
}

pub fn add(n: u64) -> u64 {
    unsafe {
        TOTAL = TOTAL + n;
        TOTAL
    }
}

pub fn magic(i: usize) -> u8 {
    let h = Header { magic: 7, size: 2 };
    let p = &h as *const Header;
    let s = unsafe { size(p) };
    MAGIC[i % LIMIT % MAGIC.len()] + s as u8
}
