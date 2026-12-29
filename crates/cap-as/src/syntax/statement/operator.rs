// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

const OPERATORS: [(&[u8], Operator); 20] = [
    (b"call", Operator::Call),
    (b"call_plt", Operator::CallPlt),
    (b"cheriot_compartment_hi", Operator::CheriotHi),
    (b"cheriot_compartment_lo_i", Operator::CheriotLoI),
    (b"cheriot_compartment_lo_s", Operator::CheriotLoS),
    (b"cheriot_compartment_size", Operator::CheriotSize),
    (b"got_pcrel_hi", Operator::GotPcrelHi),
    (b"hi", Operator::Hi),
    (b"lo", Operator::Lo),
    (b"pcrel_hi", Operator::PcrelHi),
    (b"pcrel_lo", Operator::PcrelLo),
    (b"tls_gd_pcrel_hi", Operator::TlsGdPcrelHi),
    (b"tls_ie_pcrel_hi", Operator::TlsIePcrelHi),
    (b"tlsdesc_add_lo", Operator::TlsdescAddLo),
    (b"tlsdesc_call", Operator::TlsdescCall),
    (b"tlsdesc_hi", Operator::TlsdescHi),
    (b"tlsdesc_load_lo", Operator::TlsdescLoadLo),
    (b"tprel_add", Operator::TprelAdd),
    (b"tprel_hi", Operator::TprelHi),
    (b"tprel_lo", Operator::TprelLo),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    Call,
    CallPlt,
    CheriotHi,
    CheriotLoI,
    CheriotLoS,
    CheriotSize,
    GotPcrelHi,
    Hi,
    Lo,
    None,
    PcrelHi,
    PcrelLo,
    TlsGdPcrelHi,
    TlsIePcrelHi,
    TlsdescAddLo,
    TlsdescCall,
    TlsdescHi,
    TlsdescLoadLo,
    TprelAdd,
    TprelHi,
    TprelLo,
}

impl Operator {
    pub fn name(self) -> &'static [u8] {
        let mut i = 0;
        while i < OPERATORS.len() {
            if OPERATORS[i].1 == self {
                return OPERATORS[i].0;
            }
            i += 1;
        }
        b""
    }

    pub fn parse(name: &[u8]) -> Option<Operator> {
        let mut i = 0;
        while i < OPERATORS.len() {
            if OPERATORS[i].0 == name {
                return Some(OPERATORS[i].1);
            }
            i += 1;
        }
        None
    }
}
