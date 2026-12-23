;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(relocation "NONE" 0 marker {:family :marker, :field :none, :value "", :check :none})
(relocation "32" 1 static
  {:family :absolute, :field :word32, :value "S + A", :check :either, :bits 32})
(relocation "64" 2 static {:family :absolute, :field :word64, :value "S + A", :check :none})
(relocation "RELATIVE" 3 dynamic {:family :dynamic, :field :none, :value "B + A", :check :none})
(relocation "COPY" 4 dynamic {:family :dynamic, :field :none, :value "", :check :none})
(relocation "JUMP_SLOT" 5 dynamic {:family :dynamic, :field :none, :value "S", :check :none})
(relocation "TLS_DTPMOD32" 6 dynamic
  {:family :dynamic, :field :none, :value "TLSMODULE", :check :none})
(relocation "TLS_DTPMOD64" 7 dynamic
  {:family :dynamic, :field :none, :value "TLSMODULE", :check :none})
(relocation "TLS_DTPREL32" 8 static
  {:family :thread_pointer, :field :word32, :value "S + A - DTV", :check :none})
(relocation "TLS_DTPREL64" 9 static
  {:family :thread_pointer, :field :word64, :value "S + A - DTV", :check :none})
(relocation "TLS_TPREL32" 10 dynamic
  {:family :dynamic, :field :none, :value "S + A + TLSOFFSET", :check :none})
(relocation "TLS_TPREL64" 11 dynamic
  {:family :dynamic, :field :none, :value "S + A + TLSOFFSET", :check :none})
(relocation "TLSDESC" 12 dynamic
  {:family :dynamic, :field :none, :value "TLSDESC(S + A)", :check :none})
(relocation "BRANCH" 16 static
  {:family :branch, :field :b, :value "S + A - P", :check :signed, :bits 13, :even true})
(relocation "JAL" 17 static
  {:family :jump, :field :j, :value "S + A - P", :check :signed, :bits 21, :even true})
(relocation "CALL" 18 static
  {:family :call, :field :pair, :value "S + A - P", :check :hi20, :bits 32})
(relocation "CALL_PLT" 19 static
  {:family :call, :field :pair, :value "S + A - P", :check :hi20, :bits 32})
(relocation "GOT_HI20" 20 static
  {:family :got, :field :u, :value "GOT + A - P", :check :hi20, :bits 32})
(relocation "TLS_GOT_HI20" 21 static
  {:family :got, :field :u, :value "GOT + A - P", :check :hi20, :bits 32})
(relocation "TLS_GD_HI20" 22 static
  {:family :got, :field :u, :value "GOT + A - P", :check :hi20, :bits 32})
(relocation "PCREL_HI20" 23 static
  {:family :pc_relative, :field :u, :value "S + A - P", :check :hi20, :bits 32})
(relocation "PCREL_LO12_I" 24 static
  {:family :pc_relative, :field :i, :value :label, :check :none})
(relocation "PCREL_LO12_S" 25 static
  {:family :pc_relative, :field :s, :value :label, :check :none})
(relocation "HI20" 26 static {:family :high, :field :u, :value "S + A", :check :hi20, :bits 32})
(relocation "LO12_I" 27 static {:family :low, :field :i, :value "S + A", :check :none})
(relocation "LO12_S" 28 static {:family :low, :field :s, :value "S + A", :check :none})
(relocation "TPREL_HI20" 29 static
  {:family :thread_pointer, :field :u, :value "S + A - TP", :check :hi20, :bits 32})
(relocation "TPREL_LO12_I" 30 static
  {:family :thread_pointer, :field :i, :value "S + A - TP", :check :none})
(relocation "TPREL_LO12_S" 31 static
  {:family :thread_pointer, :field :s, :value "S + A - TP", :check :none})
(relocation "TPREL_ADD" 32 marker {:family :marker, :field :none, :value "", :check :none})
(relocation "ADD8" 33 static
  {:family :add_subtract, :field :word8, :op :add, :value "V + S + A", :check :none})
(relocation "ADD16" 34 static
  {:family :add_subtract, :field :word16, :op :add, :value "V + S + A", :check :none})
(relocation "ADD32" 35 static
  {:family :add_subtract, :field :word32, :op :add, :value "V + S + A", :check :none})
(relocation "ADD64" 36 static
  {:family :add_subtract, :field :word64, :op :add, :value "V + S + A", :check :none})
(relocation "SUB8" 37 static
  {:family :add_subtract, :field :word8, :op :sub, :value "V - S - A", :check :none})
(relocation "SUB16" 38 static
  {:family :add_subtract, :field :word16, :op :sub, :value "V - S - A", :check :none})
(relocation "SUB32" 39 static
  {:family :add_subtract, :field :word32, :op :sub, :value "V - S - A", :check :none})
(relocation "SUB64" 40 static
  {:family :add_subtract, :field :word64, :op :sub, :value "V - S - A", :check :none})
(relocation "GOT32_PCREL" 41 static
  {:family :got, :field :word32, :value "GOT + A - P", :check :signed, :bits 32})
(relocation "ALIGN" 43 static {:family :align, :field :none, :value "", :check :none})
(relocation "RVC_BRANCH" 44 static
  {:family :branch, :field :cb, :value "S + A - P", :check :signed, :bits 9, :even true})
(relocation "RVC_JUMP" 45 static
  {:family :jump, :field :cj, :value "S + A - P", :check :signed, :bits 12, :even true})
(relocation "RELAX" 51 marker {:family :marker, :field :none, :value "", :check :none})
(relocation "SUB6" 52 static
  {:family :add_subtract, :field :low6, :op :sub, :value "V - S - A", :check :none})
(relocation "SET6" 53 static {:family :set, :field :low6, :value "S + A", :check :none})
(relocation "SET8" 54 static {:family :set, :field :word8, :value "S + A", :check :none})
(relocation "SET16" 55 static {:family :set, :field :word16, :value "S + A", :check :none})
(relocation "SET32" 56 static {:family :set, :field :word32, :value "S + A", :check :none})
(relocation "32_PCREL" 57 static
  {:family :pc_relative, :field :word32, :value "S + A - P", :check :signed, :bits 32})
(relocation "IRELATIVE" 58 dynamic
  {:family :dynamic, :field :none, :value "ifunc_resolver(B + A)", :check :none})
(relocation "PLT32" 59 static
  {:family :pc_relative, :field :word32, :value "S + A - P", :check :signed, :bits 32})
(relocation "SET_ULEB128" 60 static {:family :uleb, :field :uleb, :value "S + A", :check :fit})
(relocation "SUB_ULEB128" 61 static
  {:family :uleb, :field :uleb, :op :sub, :value "V - S - A", :check :fit})
(relocation "TLSDESC_HI20" 62 static
  {:family :got, :field :u, :value "GOT + A - P", :check :hi20, :bits 32})
(relocation "TLSDESC_LOAD_LO12" 63 static
  {:family :got, :field :i, :value :label, :check :none})
(relocation "TLSDESC_ADD_LO12" 64 static {:family :got, :field :i, :value :label, :check :none})
(relocation "TLSDESC_CALL" 65 marker {:family :marker, :field :none, :value "", :check :none})

(relocation "CHERI_CAPABILITY" 193 static
  {:family :capability, :field :capability, :value "CAP(S + A)", :check :aligned})
(relocation "VENDOR" 191 marker {:family :marker, :field :none, :value "", :check :none})
(relocation "CAP_CAPABILITY_READ_ONLY" 250 static
  {:family :capability, :field :capability, :value "CAP(S + A)", :check :aligned})
(relocation "CHERI_CAPABILITY_PSABI" 67 static
  {:family :capability, :field :capability, :value "CAP(S + A)", :check :aligned})
(relocation "CHERI_CAPABILITY_CODE" 68 static
  {:family :capability, :field :capability, :value "CAP(S + A)", :check :aligned})
(relocation "CHERIOT1_COMPARTMENT_CODE_HI" 220 static
  {:family :compartment, :field :u, :value "S + A - CGP or S + A - P", :check :none})
(relocation "CHERIOT1_COMPARTMENT_LO_I" 221 static
  {:family :compartment, :field :i, :value :label, :check :none})
(relocation "CHERIOT1_COMPARTMENT_LO_S" 222 static
  {:family :compartment, :field :s, :value :label, :check :none})
(relocation "CHERIOT1_COMPARTMENT_SIZE" 223 static
  {:family :compartment, :field :i, :value "size(S)", :check :none})
(relocation "CHERIOT1_COMPARTMENT_DATA_HI" 225 static
  {:family :compartment, :field :u, :value "S + A - CGP or S + A - P", :check :none})
