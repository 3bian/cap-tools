(table rv_zkn
  {:bases [rv32 rv64], :modules zkn, :status ratified, :source [riscv-opcodes "a97ddb2"],
    :imports
    [rv_zbb::rol rv_zbb::ror rv_zbb::andn rv_zbb::orn rv_zbb::xnor rv_zbkb::pack rv_zbkb::packh
      rv_zbc::clmul rv_zbc::clmulh rv_zbkx::xperm4 rv_zbkx::xperm8 rv_zknh::sha256sum0
      rv_zknh::sha256sum1 rv_zknh::sha256sig0 rv_zknh::sha256sig1]})
(alias brev8 [rd rs1] 0x68705013 0xfff0707f {:of rv_zbkb::brev8})
