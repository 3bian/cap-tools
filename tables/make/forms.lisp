;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(form workspace
  {:projects
    {:kind :vector, :of :path, :required true,
      :doc "project.lisp files built together in order"}})

(form sdk
  {:path
    {:kind :path,
      :doc "the SDK folder on disk (default for {sdk}/ when the project does not set :sdk)"}
    :board
    {:kind :reference, :doc "default board when the project and firmware do not name one"}
    :target   {:kind :text, :doc "default Cap target string (default rv32emc_xcheriot)"}
    :output
    {:kind :keyword, :one-of [:firmware :compartment :elf :pie :shared :dynamic :raw :archive],
      :doc "default output artifact kind"}
    :dynamic-linker {:kind :path, :doc "default dynamic linker path for :output :dynamic"}
    :files    {:kind :vector, :of :path, :doc "LISP files loaded with this SDK, in order"}
    :include
    {:kind :vector, :of :path,
      :doc "include folders for every compile, after the part's and the board's"}
    :force-include
    {:kind :vector, :of :path, :doc "headers included before every source (-include)"}
    :imacros
    {:kind :vector, :of :path,
      :doc "headers included for macros only before every source (-imacros)"}
    :flags
    {:kind :vector, :of :text,
      :doc "GCC/Clang-style flags for every compile, before the part's"}
    :defines  {:kind :vector, :of :text, :doc "for every compile"}
    :ignore
    {:kind :vector, :of :keyword, :one-of [:spatial :temporal],
      :doc "default safety waivers for all C/C++/Rust sources"}
    :kconfig  {:kind :map, :of :any, :doc "CONFIG_* macro definitions for generated autoconf.h"}
    :version  {:kind :map, :shape version, :doc "kernel version fields for generated version.h"}
    :link
    {:kind :map, :shape link,
      :doc "declarative native cap-ld ELF layout (replaces linker scripts)"}
    :offsets-from
    {:kind :path,
      :doc "C source whose SHN_ABS symbols generate offsets.h before main compilation"}
    :isr-tables
    {:kind :boolean,
      :doc "scan assembled objects' .intList sections and emit isr_tables.s.lisp"}
    :strerror-from
    {:kind :path, :doc "errno.h path from which to generate libc/minimal/strerror_table.h"}
    :syscall-headers
    {:kind :vector, :of :path,
      :doc "headers scanned for __syscall prototypes to generate syscalls/*.h"}
    :kobj-interfaces
    {:kind :vector, :of :path,
      :doc "FreeBSD kobj .m interface files used to generate *_if.h"}
    :generated-headers
    {:kind :map, :of :text,
      :doc "generated header files (filename -> contents) written to include/generated"}
    :include-links
    {:kind :map, :of :path,
      :doc "symlinks (name -> target path) created in include/generated"}})

(form project
  {:board    {:kind :reference, :required true, :doc "the board, by name or file"}
    :include  {:kind :vector, :of :path, :doc "files read first, in order"}
    :boards   {:kind :vector, :of :path, :doc "files of board forms"}
    :sdk      {:kind :path, :doc "the RTOS SDK folder"}
    :target   {:kind :text, :doc "Cap target string (overrides SDK default)"}
    :output
    {:kind :keyword, :one-of [:firmware :compartment :elf :pie :shared :dynamic :raw :archive],
      :doc "output artifact kind"}
    :dynamic-linker {:kind :path, :doc "dynamic linker path for :output :dynamic"}
    :mode     {:kind :keyword, :one-of [:debug :release], :doc "the default build mode"}
    :include-dirs {:kind :vector, :of :path, :doc "extra include folders for every compile"}
    :force-include
    {:kind :vector, :of :path, :doc "headers included before every source (-include)"}
    :imacros  {:kind :vector, :of :path, :doc "headers included for macros only (-imacros)"}
    :flags    {:kind :vector, :of :text, :doc "extra flags for every compile"}
    :defines  {:kind :vector, :of :text, :doc "NAME or NAME=VALUE for every C and C++ source"}
    :ignore
    {:kind :vector, :of :keyword, :one-of [:spatial :temporal],
      :doc "safety waivers for all sources in the project"}
    :kconfig  {:kind :map, :of :any, :doc "CONFIG_* macro overrides merged over SDK and board"}
    :version  {:kind :map, :shape version, :doc "kernel version overrides"}
    :link     {:kind :map, :shape link, :doc "native cap-ld layout overrides"}
    :kobj-interfaces
    {:kind :vector, :of :path,
      :doc "FreeBSD kobj .m interface files used to generate *_if.h"}
    :generated-headers
    {:kind :map, :of :text,
      :doc "generated header files (filename -> contents) written to include/generated"}
    :include-links
    {:kind :map, :of :path,
      :doc "symlinks (name -> target path) created in include/generated"}})

(form board
  {:inherit
    {:kind :name,
      :doc
      "the board this one starts from; when it is not loaded, NAME.lisp beside this board's file is read"}
    :remove
    {:kind :vector, :of :keyword,
      :doc "keys taken out of the board this one inherits or overlays"}
    :cpu
    {:kind :text,
      :doc "the core (cheriot, cheriot-ibex), for cap-riscv's machine and the oracle scripts"}
    :memory     {:kind :map, :of region, :doc "regions by name: :code, :data and others"}
    :devices    {:kind :map, :of device, :doc "memory-mapped devices by name"}
    :interrupts {:kind :vector, :of interrupt}
    :clock      {:kind :integer, :doc "the timer's ticks per second"}
    :simulation {:kind :boolean, :doc "a simulator, not hardware: defines SIMULATION"}
    :tick-rate  {:kind :integer, :doc "scheduler ticks per second, at most :clock"}
    :revocable-start
    {:kind :integer, :doc "where revocable memory starts, for :revocable-memory"}
    :revoker    {:kind :keyword, :one-of [:software :hardware :none]}
    :run        {:kind :map, :shape run, :doc "how `cap-make run` runs it"}
    :driver-include
    {:kind :vector, :of :path, :doc "include folders for its drivers, given to every compile"}
    :defines    {:kind :vector, :of :text, :doc "given to every compile"}
    :kconfig    {:kind :map, :of :any, :doc "board-level CONFIG_* definitions"}
    :dts
    {:kind :map, :shape dts,
      :doc "Cap LISP devicetree description used to generate devicetree_generated.h"}})

(form compartment
  {:sources
    {:kind :vector, :of source, :required true,
      :doc "each a path, or a source map for flags of its own"}
    :include  {:kind :vector, :of :path, :doc "include folders"}
    :force-include
    {:kind :vector, :of :path, :doc "headers included before every source (-include)"}
    :defines  {:kind :vector, :of :text}
    :flags
    {:kind :vector, :of :text,
      :doc "more GCC/Clang-style flags for cap-lang-cc and cap-lang-c++"}
    :revocable-memory
    {:kind :boolean, :doc "defines REVOKABLE_MEMORY_START from the board's :revocable-start"}
    :role
    {:kind :keyword,
      :one-of [:scheduler :allocator :token-library :software-revoker :switcher :loader],
      :doc
      "an RTOS core part: in every firmware (:software-revoker only on a board with :revoker :software); cap-ld --firmware places it and describes it in the loader header"}
    :needs
    {:kind :vector, :of :name,
      :doc "libraries this one needs: planned and linked whenever it is"}
    :shared-objects
    {:kind :vector, :of shared,
      :doc
      "shared objects every firmware holding this part has (the allocator's epoch and hazard pointers)"}
    :ignore
    {:kind :vector, :of :keyword, :one-of [:spatial :temporal],
      :doc
      "guarantees given up for this part's C, C++ and Rust sources (cap-infer's --ignore-spatial and --ignore-temporal; add-cap-cpp-rtos 6.4): its unproven regions are written as unsafe_region facts and counted"}
    :exports  {:kind :vector, :of :name, :doc "the entry points other compartments call"}})

(form library
  {:sources  {:kind :vector, :of source, :required true}
    :include  {:kind :vector, :of :path}
    :force-include {:kind :vector, :of :path}
    :defines  {:kind :vector, :of :text}
    :flags    {:kind :vector, :of :text}
    :role
    {:kind :keyword,
      :one-of [:scheduler :allocator :token-library :software-revoker :switcher :loader],
      :doc
      "an RTOS core part: in every firmware (:software-revoker only on a board with :revoker :software); cap-ld --firmware places it and describes it in the loader header"}
    :needs
    {:kind :vector, :of :name,
      :doc "libraries this one needs: planned and linked whenever it is"}
    :shared-objects
    {:kind :vector, :of shared,
      :doc
      "shared objects every firmware holding this part has (the allocator's epoch and hazard pointers)"}
    :ignore
    {:kind :vector, :of :keyword, :one-of [:spatial :temporal],
      :doc
      "guarantees given up for this part's C, C++ and Rust sources (cap-infer's --ignore-spatial and --ignore-temporal; add-cap-cpp-rtos 6.4): its unproven regions are written as unsafe_region facts and counted"}
    :exports  {:kind :vector, :of :name}})

(form firmware
  {:board          {:kind :reference, :doc "overrides the project's board"}
    :target         {:kind :text, :doc "overrides target string"}
    :output
    {:kind :keyword, :one-of [:firmware :compartment :elf :pie :shared :dynamic :raw :archive],
      :doc "overrides output artifact kind"}
    :dynamic-linker {:kind :path, :doc "dynamic linker path for :output :dynamic"}
    :libraries      {:kind :vector, :of :name}
    :compartments   {:kind :vector, :of :name, :required true}
    :threads        {:kind :vector, :of thread, :required true}
    :shared-objects {:kind :vector, :of shared}
    :tests
    {:kind :vector, :of test,
      :doc "the tests, in the order run_all_tests calls them (generated include/tests.h)"}
    :unsafe-regions
    {:kind :integer,
      :doc
      "the recorded number of unsafe regions (unsafe_region facts) in its units; a build with another number fails with B015 (add-cap-cpp-rtos 6.4)"}
    :heap           {:kind :integer, :doc "heap bytes"}
    :guard-pages
    {:kind :boolean, :doc "insert a 4 KiB guard gap below every thread stack"}
    :defines        {:kind :vector, :of :text, :doc "extra defines for every compile"}
    :flags          {:kind :vector, :of :text, :doc "extra flags for every compile"}
    :kconfig        {:kind :map, :of :any, :doc "CONFIG_* overrides for this firmware"}
    :version        {:kind :map, :shape version, :doc "kernel version overrides"}
    :link           {:kind :map, :shape link, :doc "native cap-ld ELF layout"}
    :offsets-from   {:kind :path, :doc "C source whose SHN_ABS symbols generate offsets.h"}
    :isr-tables     {:kind :boolean, :doc "generate isr_tables.s.lisp from .intList sections"}
    :strerror-from  {:kind :path, :doc "errno.h path for generated strerror_table.h"}
    :syscall-headers
    {:kind :vector, :of :path, :doc "headers scanned for __syscall prototypes"}
    :kobj-interfaces
    {:kind :vector, :of :path,
      :doc "FreeBSD kobj .m interface files used to generate *_if.h"}
    :generated-headers
    {:kind :map, :of :text,
      :doc "generated header files (filename -> contents) written to include/generated"}
    :include-links
    {:kind :map, :of :path,
      :doc "symlinks (name -> target path) created in include/generated"}})

(shape version
  {:major {:kind :integer, :required true}
    :minor {:kind :integer, :required true}
    :patch {:kind :integer, :required true}
    :tweak {:kind :integer}
    :build {:kind :text}})

(shape link
  {:entry         {:kind :text, :doc "entry symbol (--entry)"}
    :gc            {:kind :boolean, :doc "drop unreachable sections (--gc)"}
    :no-relax      {:kind :boolean, :doc "disable linker relaxation (--no-relax)"}
    :section-start
    {:kind :map, :of :integer, :doc "output section start addresses (--section-start)"}
    :align         {:kind :map, :of :integer, :doc "output section alignments (--align)"}
    :load-address
    {:kind :map, :of :integer, :doc "output section LMA addresses (--load-address)"}
    :groups
    {:kind :vector, :of link-group,
      :doc "input-to-output section rules (--group/--keep/--sort-by-name)"}
    :order         {:kind :vector, :of :text, :doc "output section order (--order)"}
    :defines       {:kind :map, :of :any, :doc "linker-defined symbols (--define)"}
    :keep          {:kind :vector, :of :text, :doc "extra --keep patterns"}
    :sort-by-name  {:kind :vector, :of :text, :doc "extra --sort-by-name patterns"}
    :discard       {:kind :vector, :of :text, :doc "discarded section patterns (--discard)"}})

(shape link-group
  {:out     {:kind :text, :required true}
    :pattern {:kind :text, :required true}
    :keep    {:kind :boolean}
    :sort    {:kind :boolean}})

(shape dts
  {:chosen {:kind :map, :of :text, :doc "chosen property name -> node label or path"}
    :nodes
    {:kind :vector, :of dts-node, :required true, :doc "devicetree nodes in dependency order"}})

(shape dts-node
  {:path       {:kind :text, :required true}
    :label      {:kind :text}
    :labels     {:kind :vector, :of :text}
    :status     {:kind :text}
    :compatible {:kind :vector, :of :text}
    :reg        {:kind :vector, :of :integer}
    :reg-names  {:kind :vector, :of :text}
    :interrupts {:kind :vector, :of dts-irq}
    :irq-level  {:kind :integer}
    :interrupt-parent {:kind :text}
    :requires   {:kind :vector, :of :text}
    :props      {:kind :map, :of :any}})

(shape dts-irq
  {:irq        {:kind :integer, :required true}
    :priority   {:kind :integer}
    :controller {:kind :text}})

(shape region
  {:origin {:kind :integer, :required true}
    :size   {:kind :integer, :required true}})

(shape device
  {:address   {:kind :integer, :required true}
    :size      {:kind :integer, :required true}
    :interrupt {:kind :name}})

(shape interrupt
  {:name     {:kind :name, :required true}
    :number   {:kind :integer, :required true}
    :priority {:kind :integer, :required true}
    :edge-triggered {:kind :boolean}})

(shape source
  {:path          {:kind :path, :required true}
    :flags
    {:kind :vector, :of :text, :doc "more GCC/Clang-style flags, for this source"}
    :force-include {:kind :vector, :of :path}})

(shape test
  {:name         {:kind :name, :required true, :doc "the entry point is test_NAME"}
    :compartment
    {:kind :name,
      :doc "its compartment: the prototype carries cheri_compartment unless :absorbed"}
    :title        {:kind :text, :doc "what the runner prints; the name when absent"}
    :absorbed
    {:kind :boolean, :doc "its source is compiled into the runner: a plain prototype"}
    :enabled-only
    {:kind :boolean, :doc "built but not called: only a TestEnabled_NAME constant"}
    :enabled
    {:kind :boolean, :doc "for :enabled-only, the constant's value (default true)"}})

(shape run
  {:target  {:kind :text, :doc "cap-riscv's --target; rv32emc_xcheriot when omitted"}
    :options
    {:kind :vector, :of :text, :doc "more cap-riscv options, such as --core and devices"}})

(shape thread
  {:name                 {:kind :name, :required true}
    :compartment          {:kind :name, :required true}
    :entry                {:kind :name, :required true}
    :priority             {:kind :integer, :required true}
    :stack-size           {:kind :integer, :required true}
    :guard-page           {:kind :boolean, :doc "insert a 4 KiB guard gap below this thread stack"}
    :trusted-stack-frames {:kind :integer, :required true}})

(shape shared
  {:name    {:kind :name, :required true}
    :size    {:kind :integer, :doc "bytes; or give :size-per-thread"}
    :size-per-thread
    {:kind :integer, :doc "bytes per firmware thread (xmake.lua:1077's hazard pointers)"}
    :readers {:kind :vector, :of :name}
    :writers {:kind :vector, :of :name}})
