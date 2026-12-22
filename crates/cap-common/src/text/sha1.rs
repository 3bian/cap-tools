// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

const INITIAL: [u32; 5] = [
    0x6745_2301,
    0xefcd_ab89,
    0x98ba_dcfe,
    0x1032_5476,
    0xc3d2_e1f0,
];
const ROUNDS: [u32; 4] = [0x5a82_7999, 0x6ed9_eba1, 0x8f1b_bcdc, 0xca62_c1d6];

#[derive(Clone, Copy)]
pub struct Sha1 {
    state: [u32; 5],
    block: [u8; 64],
    fill: usize,
    length: u64,
}

fn rotate(x: u32, n: u32) -> u32 {
    x.rotate_left(n)
}

impl Sha1 {
    pub fn new() -> Sha1 {
        Sha1 {
            state: INITIAL,
            block: [0; 64],
            fill: 0,
            length: 0,
        }
    }

    pub fn update(&mut self, bytes: &[u8]) {
        let mut i = 0;
        while i < bytes.len() {
            self.block[self.fill] = bytes[i];
            self.fill += 1;
            if self.fill == 64 {
                self.compress();
                self.fill = 0;
            }
            i += 1;
        }
        self.length = self.length.wrapping_add(bytes.len() as u64);
    }

    pub fn finish(&mut self) -> [u8; 20] {
        let bits = self.length.wrapping_mul(8);
        self.block[self.fill] = 0x80;
        self.fill += 1;
        if self.fill > 56 {
            while self.fill < 64 {
                self.block[self.fill] = 0;
                self.fill += 1;
            }
            self.compress();
            self.fill = 0;
        }
        while self.fill < 56 {
            self.block[self.fill] = 0;
            self.fill += 1;
        }
        let mut k = 0;
        while k < 8 {
            self.block[56 + k] = (bits >> (56 - 8 * k)) as u8;
            k += 1;
        }
        self.compress();
        self.fill = 0;
        let mut output = [0u8; 20];
        let mut i = 0;
        while i < 20 {
            output[i] = (self.state[i / 4] >> (24 - 8 * (i % 4))) as u8;
            i += 1;
        }
        output
    }

    fn compress(&mut self) {
        let mut words = [0u32; 80];
        let mut i = 0;
        while i < 16 {
            words[i] = (u32::from(self.block[4 * i]) << 24)
                | (u32::from(self.block[4 * i + 1]) << 16)
                | (u32::from(self.block[4 * i + 2]) << 8)
                | u32::from(self.block[4 * i + 3]);
            i += 1;
        }
        while i < 80 {
            words[i] = rotate(
                words[i - 3] ^ words[i - 8] ^ words[i - 14] ^ words[i - 16],
                1,
            );
            i += 1;
        }
        let mut a = self.state[0];
        let mut b = self.state[1];
        let mut c = self.state[2];
        let mut d = self.state[3];
        let mut e = self.state[4];
        i = 0;
        while i < 80 {
            let mixed = match i / 20 {
                0 => (b & c) | (!b & d),
                2 => (b & c) | (b & d) | (c & d),
                _ => b ^ c ^ d,
            };
            let next = rotate(a, 5)
                .wrapping_add(mixed)
                .wrapping_add(e)
                .wrapping_add(words[i])
                .wrapping_add(ROUNDS[i / 20]);
            e = d;
            d = c;
            c = rotate(b, 30);
            b = a;
            a = next;
            i += 1;
        }
        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
    }
}

pub fn digest(bytes: &[u8]) -> [u8; 20] {
    let mut sha = Sha1::new();
    sha.update(bytes);
    sha.finish()
}
