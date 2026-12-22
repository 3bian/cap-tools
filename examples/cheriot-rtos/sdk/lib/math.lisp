;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(library math32
  {:include ["{sdk}/third_party/msun/include" "{sdk}/lib/math"]
   :force-include ["{sdk}/lib/math/math.h" "{sdk}/lib/math/compat.h"]
   :sources ["{sdk}/third_party/msun/e_expf.c" "{sdk}/third_party/msun/e_logf.c"
             "{sdk}/third_party/msun/e_log2f.c" "{sdk}/third_party/msun/e_log10f.c"
             "{sdk}/third_party/msun/e_sqrtf.c" "{sdk}/third_party/msun/s_exp2f.c"
             "{sdk}/third_party/msun/s_floorf.c" "{sdk}/third_party/msun/s_fmaximum_numf.c"
             "{sdk}/third_party/msun/s_fminimum_numf.c" "{sdk}/third_party/msun/s_roundf.c"
             "{sdk}/third_party/msun/s_ceilf.c"]})

(library math64
  {:include ["{sdk}/third_party/msun/include" "{sdk}/lib/math"]
   :force-include ["{sdk}/lib/math/math.h" "{sdk}/lib/math/compat.h"]
   :sources ["{sdk}/third_party/msun/e_exp.c" "{sdk}/third_party/msun/e_log.c"
             "{sdk}/third_party/msun/e_log2.c" "{sdk}/third_party/msun/e_log10.c"
             "{sdk}/third_party/msun/e_sqrt.c" "{sdk}/third_party/msun/s_exp2.c"
             "{sdk}/third_party/msun/s_floor.c" "{sdk}/third_party/msun/s_fmaximum_num.c"
             "{sdk}/third_party/msun/s_fminimum_num.c" "{sdk}/third_party/msun/s_round.c"
             "{sdk}/third_party/msun/s_ceil.c"]})

(library math {:needs [math32 math64], :sources []})
