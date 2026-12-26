// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT
//
// Vault compartment holding an isolated secret token (OS-012).

static SECRET_TAG: u32 = 0x5345_414Cu32;

#[compartment = "rust_vault"]
#[entry]
#[unsafe(no_mangle)]
pub extern "C" fn vault_seal(payload: u32) -> u32 {
    payload ^ SECRET_TAG
}

#[compartment = "rust_vault"]
#[entry]
#[unsafe(no_mangle)]
pub extern "C" fn vault_verify(sealed: u32, expected: u32) -> i32 {
    if (sealed ^ SECRET_TAG) == expected { 0 } else { -1 }
}
