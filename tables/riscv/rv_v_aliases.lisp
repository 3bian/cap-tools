(table rv_v_aliases
  {:bases [rv32 rv64], :modules [v aliases], :status ratified,
    :source [riscv-opcodes "a97ddb2"]})
(alias vl1r.v [rs1 vd] 0x02800007 0xfff0707f {:of rv_v::vl1re8.v})
(alias vl2r.v [rs1 vd] 0x22800007 0xfff0707f {:of rv_v::vl2re8.v})
(alias vl4r.v [rs1 vd] 0x62800007 0xfff0707f {:of rv_v::vl4re8.v})
(alias vl8r.v [rs1 vd] 0xe2800007 0xfff0707f {:of rv_v::vl8re8.v})
(alias vle1.v [rs1 vd] 0x02b00007 0xfff0707f {:of rv_v::vlm.v})
(alias vse1.v [rs1 vs3] 0x02b00027 0xfff0707f {:of rv_v::vsm.v})
(alias vfredsum.vs [vm vs2 vs1 vd] 0x04001057 0xfc00707f {:of rv_v::vfredusum.vs})
(alias vfwredsum.vs [vm vs2 vs1 vd] 0xc4001057 0xfc00707f {:of rv_v::vfwredusum.vs})
(alias vpopc.m [vm vs2 rd] 0x40082057 0xfc0ff07f {:of rv_v::vcpop.m})
(alias vmornot.mm [vs2 vs1 vd] 0x72002057 0xfe00707f {:of rv_v::vmorn.mm})
(alias vmandnot.mm [vs2 vs1 vd] 0x62002057 0xfe00707f {:of rv_v::vmandn.mm})
