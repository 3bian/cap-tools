;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(library softfloat32add
  {:defines ["__SOFTFP__"]
   :force-include ["{sdk}/lib/softfloat/softfloat.h"]
   :sources ["{sdk}/third_party/compiler-rt/fp_mode.c" "{sdk}/third_party/compiler-rt/addsf3.c"]})

(library softfloat64add
  {:defines ["__SOFTFP__"]
   :force-include ["{sdk}/lib/softfloat/softfloat.h"]
   :sources ["{sdk}/third_party/compiler-rt/fp_mode.c" "{sdk}/third_party/compiler-rt/adddf3.c"]})

(library softfloat32sub
  {:defines ["__SOFTFP__"]
   :force-include ["{sdk}/lib/softfloat/softfloat.h"]
   :sources ["{sdk}/third_party/compiler-rt/fp_mode.c" "{sdk}/third_party/compiler-rt/subsf3.c"]})

(library softfloat64sub
  {:defines ["__SOFTFP__"]
   :force-include ["{sdk}/lib/softfloat/softfloat.h"]
   :sources ["{sdk}/third_party/compiler-rt/fp_mode.c" "{sdk}/third_party/compiler-rt/subdf3.c"]})

(library softfloat32mul
  {:defines ["__SOFTFP__"]
   :force-include ["{sdk}/lib/softfloat/softfloat.h"]
   :sources ["{sdk}/third_party/compiler-rt/fp_mode.c" "{sdk}/third_party/compiler-rt/mulsf3.c"]})

(library softfloat64mul
  {:defines ["__SOFTFP__"]
   :force-include ["{sdk}/lib/softfloat/softfloat.h"]
   :sources ["{sdk}/third_party/compiler-rt/fp_mode.c" "{sdk}/third_party/compiler-rt/muldf3.c"]})

(library softfloat32div
  {:defines ["__SOFTFP__"]
   :force-include ["{sdk}/lib/softfloat/softfloat.h"]
   :sources ["{sdk}/third_party/compiler-rt/fp_mode.c" "{sdk}/third_party/compiler-rt/divsf3.c"]})

(library softfloat64div
  {:defines ["__SOFTFP__"]
   :force-include ["{sdk}/lib/softfloat/softfloat.h"]
   :sources ["{sdk}/third_party/compiler-rt/fp_mode.c" "{sdk}/third_party/compiler-rt/divdf3.c"]})

(library softfloat32neg
  {:defines ["__SOFTFP__"]
   :force-include ["{sdk}/lib/softfloat/softfloat.h"]
   :sources ["{sdk}/third_party/compiler-rt/fp_mode.c" "{sdk}/third_party/compiler-rt/negsf2.c"]})

(library softfloat32compare
  {:defines ["__SOFTFP__"]
   :force-include ["{sdk}/lib/softfloat/softfloat.h"]
   :sources ["{sdk}/third_party/compiler-rt/fp_mode.c"
             "{sdk}/third_party/compiler-rt/comparesf2.c"]})

(library softfloat32pow
  {:defines ["__SOFTFP__"]
   :force-include ["{sdk}/lib/softfloat/softfloat.h"]
   :sources ["{sdk}/third_party/compiler-rt/fp_mode.c" "{sdk}/third_party/compiler-rt/powisf2.c"]})

(library softfloat32complex
  {:defines ["__SOFTFP__"]
   :force-include ["{sdk}/lib/softfloat/softfloat.h"]
   :sources ["{sdk}/third_party/compiler-rt/fp_mode.c" "{sdk}/third_party/compiler-rt/mulsc3.c"
             "{sdk}/third_party/compiler-rt/divsc3.c"]})

(library softfloat64neg
  {:defines ["__SOFTFP__"]
   :force-include ["{sdk}/lib/softfloat/softfloat.h"]
   :sources ["{sdk}/third_party/compiler-rt/fp_mode.c" "{sdk}/third_party/compiler-rt/negdf2.c"]})

(library softfloat64compare
  {:defines ["__SOFTFP__"]
   :force-include ["{sdk}/lib/softfloat/softfloat.h"]
   :sources ["{sdk}/third_party/compiler-rt/fp_mode.c"
             "{sdk}/third_party/compiler-rt/comparedf2.c"]})

(library softfloat64pow
  {:defines ["__SOFTFP__"]
   :force-include ["{sdk}/lib/softfloat/softfloat.h"]
   :sources ["{sdk}/third_party/compiler-rt/fp_mode.c" "{sdk}/third_party/compiler-rt/powidf2.c"]})

(library softfloat64complex
  {:defines ["__SOFTFP__"]
   :force-include ["{sdk}/lib/softfloat/softfloat.h"]
   :sources ["{sdk}/third_party/compiler-rt/fp_mode.c" "{sdk}/third_party/compiler-rt/muldc3.c"
             "{sdk}/third_party/compiler-rt/divdc3.c"]})

(library softfloat3264convert
  {:defines ["__SOFTFP__"]
   :force-include ["{sdk}/lib/softfloat/softfloat.h"]
   :sources ["{sdk}/third_party/compiler-rt/fp_mode.c"
             "{sdk}/third_party/compiler-rt/truncdfsf2.c"
             "{sdk}/third_party/compiler-rt/extendsfdf2.c"
             "{sdk}/third_party/compiler-rt/fixunsdfsi.c"
             "{sdk}/third_party/compiler-rt/floatunsidf.c"]})

(library softfloat3216convert
  {:defines ["__SOFTFP__"]
   :force-include ["{sdk}/lib/softfloat/softfloat.h"]
   :sources ["{sdk}/third_party/compiler-rt/fp_mode.c"
             "{sdk}/third_party/compiler-rt/extendhfsf2.c"
             "{sdk}/third_party/compiler-rt/truncsfhf2.c"]})

(library softfloat32convert
  {:needs [softfloat64mul softfloat64add softfloat3264convert]
   :defines ["__SOFTFP__"]
   :force-include ["{sdk}/lib/softfloat/softfloat.h"]
   :sources ["{sdk}/third_party/compiler-rt/fp_mode.c" "{sdk}/third_party/compiler-rt/fixsfsi.c"
             "{sdk}/third_party/compiler-rt/fixsfdi.c"
             "{sdk}/third_party/compiler-rt/fixunssfsi.c"
             "{sdk}/third_party/compiler-rt/fixunssfdi.c"
             "{sdk}/third_party/compiler-rt/floatsisf.c"
             "{sdk}/third_party/compiler-rt/floatdisf.c"
             "{sdk}/third_party/compiler-rt/floattisf.c"
             "{sdk}/third_party/compiler-rt/floatunsisf.c"
             "{sdk}/third_party/compiler-rt/floatundisf.c"
             "{sdk}/third_party/compiler-rt/floatuntisf.c"]})

(library softfloat64convert
  {:needs [softfloat3264convert]
   :defines ["__SOFTFP__"]
   :force-include ["{sdk}/lib/softfloat/softfloat.h"]
   :sources ["{sdk}/third_party/compiler-rt/fp_mode.c" "{sdk}/third_party/compiler-rt/fixdfsi.c"
             "{sdk}/third_party/compiler-rt/fixdfdi.c"
             "{sdk}/third_party/compiler-rt/fixunsdfdi.c"
             "{sdk}/third_party/compiler-rt/floatsidf.c"
             "{sdk}/third_party/compiler-rt/floatdidf.c"
             "{sdk}/third_party/compiler-rt/floattidf.c"
             "{sdk}/third_party/compiler-rt/floatundidf.c"
             "{sdk}/third_party/compiler-rt/floatuntidf.c"]})

(library softfloat32
  {:needs [softfloat32add softfloat32sub softfloat32mul softfloat32div softfloat32neg
           softfloat32convert softfloat32compare]
   :sources []})

(library softfloat64
  {:needs [softfloat64add softfloat64sub softfloat64mul softfloat64div softfloat64neg
           softfloat64convert softfloat64compare]
   :sources []})

(library softfloat
  {:needs [softfloat32 softfloat64 softfloat3264convert]
   :force-include ["{sdk}/lib/softfloat/softfloat.h"]
   :sources ["{sdk}/third_party/compiler-rt/fp_mode.c"]})

(library softfloatall
  {:needs [softfloat softfloat32pow softfloat64pow softfloat32complex softfloat64complex]
   :sources []})
