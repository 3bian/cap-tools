;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(board sail
  {:cpu "cheriot"
   :defines ["SAIL" "RISCV_HTIF"]
   :driver-include ["{sdk}/include/platform/sail" "{sdk}/include/platform/generic-riscv"]
   :revoker :software
   :revocable-start #x80000000
   :clock 20000
   :tick-rate 10
   :simulation true
   :interrupts [{:name FakeInterrupt, :number 4, :priority 2}]
   :devices {:clint  {:address #x2000000, :size #x10000}
             :shadow {:address #x83000000, :size #x4000}
             :uart   {:address #x10000000, :size #x100}}
   :memory {:ram {:origin #x80000000, :size #x100000}}
   :run {:options ["--core" "plain"]}})
