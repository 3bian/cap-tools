// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT
//
// Client compartment calling across a CHERIoT compartment boundary into rust_vault (OS-012).

unsafe extern "C" {
    #[compartment = "rust_vault"]
    #[entry]
    fn vault_seal(payload: u32) -> u32;
    #[compartment = "rust_vault"]
    #[entry]
    fn vault_verify(sealed: u32, expected: u32) -> i32;
}

#[compartment = "rust_client"]
#[entry]
#[unsafe(no_mangle)]
pub extern "C" fn run() -> i32 {
    let payload: u32 = 0x1234_5678u32;
    let sealed = unsafe { vault_seal(payload) };
    if sealed == payload {
        return 2;
    }
    let ok = unsafe { vault_verify(sealed, payload) };
    if ok == 0 { 0 } else { 3 }
}
