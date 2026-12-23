(table rv_zvks
  {:bases [rv32 rv64], :modules zvks, :status ratified, :source [riscv-opcodes "a97ddb2"],
    :imports
    [rv_zvbb::vandn.vv rv_zvbb::vandn.vx rv_zvbb::vbrev8.v rv_zvbb::vrev8.v rv_zvbb::vrol.vv
      rv_zvbb::vrol.vx rv_zvbb::vror.vv rv_zvbb::vror.vx rv_zvbb::vror.vi rv_zvksed::vsm4k.vi
      rv_zvksed::vsm4r.vv rv_zvksed::vsm4r.vs rv_zvksh::vsm3c.vi rv_zvksh::vsm3me.vv]})
