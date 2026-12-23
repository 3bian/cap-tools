;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(record header
  {:cites "types.h:313-660; firmware.rwdata.ldscript.in:104-212"})
(field header cap-relocs
  {:kind :range, :shift 2, :value :image-cap-relocs, :cite "types.h:357; rwdata:110-112"})
(field header switcher
  {:kind :record, :value switcher, :cite "types.h:369-467; rwdata:115"})
(field header scheduler
  {:kind :record, :value privileged, :compartment "scheduler", :cite "rwdata:130-145"})
(field header allocator
  {:kind :record, :value privileged, :compartment "allocator", :cite "rwdata:149-164"})
(field header token-library
  {:kind :record, :value privileged-library, :compartment "token_library",
    :cite "rwdata:168-183"})
(field header software-revoker
  {:kind :record, :value privileged, :compartment "software_revoker", :when :software-revoker,
    :cite "types.h:540-544; rwdata:188"})
(field header magic
  {:kind :u32, :value 0x196823d6, :cite "types.h:645; rwdata:196"})
(field header library-count     {:kind :u16, :value :library-count, :cite "rwdata:199"})
(field header compartment-count {:kind :u16, :value :compartment-count, :cite "rwdata:202"})
(field header initialisers
  {:kind :range, :shift 0, :value :initialisers, :cite "rwdata:206-207"})

(record switcher {:size 24, :cites "types.h:369-467"})
(field switcher code                   {:kind :range, :shift 0, :value :switcher-code})
(field switcher cross-call-return      {:kind :u16, :value :from-object})
(field switcher sealing-key            {:kind :u16, :value :from-object})
(field switcher scheduler-pcc          {:kind :u16, :value :from-object})
(field switcher scheduler-cgp          {:kind :u16, :value :from-object})
(field switcher scheduler-csp          {:kind :u16, :value :from-object})
(field switcher exception-entry        {:kind :u16, :value :from-object})
(field switcher export-table           {:kind :range, :shift 0, :value :switcher-export-table})

(record privileged {:size 30, :cites "types.h:469-521"})
(field privileged code           {:kind :range, :shift 0, :value :code-bytes})
(field privileged data           {:kind :range, :shift 2, :value :globals})
(field privileged import-table   {:kind :range, :shift 0, :value :imports})
(field privileged export-table   {:kind :range, :shift 0, :value :export-table})
(field privileged sealed-objects {:kind :range, :shift 0, :value :sealed})

(record privileged-library {:size 30, :cites "rwdata:168-183"})
(field privileged-library code           {:kind :range, :shift 0, :value :code-bytes})
(field privileged-library data           {:kind :range, :shift 2, :value :zero})
(field privileged-library import-table   {:kind :range, :shift 0, :value :imports})
(field privileged-library export-table   {:kind :range, :shift 0, :value :export-table})
(field privileged-library sealed-objects {:kind :range, :shift 0, :value :zero})

(record compartment-header {:size 34, :cites "types.h:670-753"})
(field compartment-header code
  {:kind :range, :shift 3, :round :up, :value :code,
    :cite "CodeSizeShift = 3; (SIZEOF + 7) / 8"})
(field compartment-header import-table-size     {:kind :u16, :value :imports-end})
(field compartment-header export-table          {:kind :range, :shift 0, :value :export-table})
(field compartment-header data
  {:kind :range, :shift 2, :value :globals, :library :zero,
    :check "globals < 0x40000 and a multiple of 4"})
(field compartment-header initialised-data-size
  {:kind :u16, :value :bss-offset, :library :zero,
    :cite "bytes, as the template writes it, though types.h says data units"})
(field compartment-header cap-relocs            {:kind :range, :shift 0, :value :cap-relocs})
(field compartment-header sealed-objects        {:kind :range, :shift 0, :value :sealed})

(record thread-info {:cites "types.h:822-950; rwdata:231-240"})
(field thread-info thread-count {:kind :u16, :value :thread-count})

(record thread-config {:size 18, :cites "types.h:795-818"})
(field thread-config priority      {:kind :u16, :value :priority})
(field thread-config entry-point
  {:kind :u32, :value :entry-export-entry,
    :cite "the address of the export entry for the thread's entry point"})
(field thread-config stack         {:kind :range, :shift 0, :value :stack})
(field thread-config trusted-stack {:kind :range, :shift 0, :value :trusted-stack})

(record import-entry
  {:size 8, :cites "types.h:960-1034: a capability; on load an address and sizeAndPermissions"})
(constant import-permit-load            0x80000000)
(constant import-permit-store           0x40000000)
(constant import-permit-load-store-cap  0x20000000)
(constant import-permit-load-mutable    0x10000000)
(constant import-permit-load-global     0x08000000)
(constant import-reserved-mask          0xff000000)

(record export-table
  {:size 20,
    :cites
    "types.h:1047-1080: pcc and cgp (8-byte capabilities), errorHandler u16, errorHandlerStackless u16 (0xffff: none)"})

(record export-entry {:size 4, :cites "types.h:1103-1150"})
(field export-entry function-start     {:kind :u16})
(field export-entry minimum-stack-size {:kind :u8})
(field export-entry flags
  {:kind :u8,
    :cite
    "bits 0-2 argument registers; 3-4 interrupt status (0 inherited, 1 enabled, 2 disabled); bit 5 sealing-type entry"})

(record cap-reloc
  {:size 20, :cites "types.h:18-30: addr, base, offset, len, flags (FunctionBit 0x80000000)"})
