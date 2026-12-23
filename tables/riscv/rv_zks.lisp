(table rv_zks
  {:bases [rv32 rv64], :modules zks, :status ratified, :source [riscv-opcodes "a97ddb2"],
    :imports
    [rv_zbb::rol rv_zbb::ror rv_zbb::andn rv_zbb::orn rv_zbb::xnor rv_zbkb::pack rv_zbkb::packh
      rv_zbc::clmul rv_zbc::clmulh rv_zbkx::xperm4 rv_zbkx::xperm8 rv_zksed::sm4ed
      rv_zksed::sm4ks rv_zksh::sm3p0 rv_zksh::sm3p1]})
(alias brev8 [rd rs1] 0x68705013 0xfff0707f {:of rv_zbkb::brev8})
