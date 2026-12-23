(table rv_zbkb
  {:bases [rv32 rv64], :modules zbkb, :status ratified, :source [riscv-opcodes "a97ddb2"],
    :imports [rv_zbb::rol rv_zbb::ror rv_zbb::andn rv_zbb::orn rv_zbb::xnor]})
(insn pack [rd rs1 rs2] 0x08004033 0xfe00707f)
(insn packh [rd rs1 rs2] 0x08007033 0xfe00707f)
(insn brev8 [rd rs1] 0x68705013 0xfff0707f)
