;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(vector-row fadd-f32-v {:priority 10, :requires (and v f),
    :key [fadd f32 scalable unmasked], :vtype {:sew 32},
    :emit (vfadd.vv ?d ?a ?b)})
(vector-row fadd-f32-scalar {:priority 0,
    :key [fadd f32 scalable unmasked],
    :emit (scalar-loop ?i ?n (store ?d ?i (add.wrap (load ?a ?i) (load ?b ?i))))})

(vector-row fadd-f64-v {:priority 10, :requires (and v d),
    :key [fadd f64 scalable unmasked], :vtype {:sew 64},
    :emit (vfadd.vv ?d ?a ?b)})
(vector-row fadd-f64-scalar {:priority 0,
    :key [fadd f64 scalable unmasked],
    :emit (scalar-loop ?i ?n (store ?d ?i (add.wrap (load ?a ?i) (load ?b ?i))))})

(vector-row add-f32-v {:priority 10, :requires (and v f),
    :key [add f32 scalable unmasked], :vtype {:sew 32},
    :emit (vfadd.vv ?d ?a ?b)})
(vector-row add-f32-scalar {:priority 0,
    :key [add f32 scalable unmasked],
    :emit (scalar-loop ?i ?n (store ?d ?i (add.wrap (load ?a ?i) (load ?b ?i))))})

(vector-row add-f64-v {:priority 10, :requires (and v d),
    :key [add f64 scalable unmasked], :vtype {:sew 64},
    :emit (vfadd.vv ?d ?a ?b)})
(vector-row add-f64-scalar {:priority 0,
    :key [add f64 scalable unmasked],
    :emit (scalar-loop ?i ?n (store ?d ?i (add.wrap (load ?a ?i) (load ?b ?i))))})

(vector-row fsub-f32-v {:priority 10, :requires (and v f),
    :key [fsub f32 scalable unmasked], :vtype {:sew 32},
    :emit (vfsub.vv ?d ?a ?b)})
(vector-row fsub-f32-scalar {:priority 0,
    :key [fsub f32 scalable unmasked],
    :emit (scalar-loop ?i ?n (store ?d ?i (sub.wrap (load ?a ?i) (load ?b ?i))))})

(vector-row fsub-f64-v {:priority 10, :requires (and v d),
    :key [fsub f64 scalable unmasked], :vtype {:sew 64},
    :emit (vfsub.vv ?d ?a ?b)})
(vector-row fsub-f64-scalar {:priority 0,
    :key [fsub f64 scalable unmasked],
    :emit (scalar-loop ?i ?n (store ?d ?i (sub.wrap (load ?a ?i) (load ?b ?i))))})

(vector-row sub-f32-v {:priority 10, :requires (and v f),
    :key [sub f32 scalable unmasked], :vtype {:sew 32},
    :emit (vfsub.vv ?d ?a ?b)})
(vector-row sub-f32-scalar {:priority 0,
    :key [sub f32 scalable unmasked],
    :emit (scalar-loop ?i ?n (store ?d ?i (sub.wrap (load ?a ?i) (load ?b ?i))))})

(vector-row sub-f64-v {:priority 10, :requires (and v d),
    :key [sub f64 scalable unmasked], :vtype {:sew 64},
    :emit (vfsub.vv ?d ?a ?b)})
(vector-row sub-f64-scalar {:priority 0,
    :key [sub f64 scalable unmasked],
    :emit (scalar-loop ?i ?n (store ?d ?i (sub.wrap (load ?a ?i) (load ?b ?i))))})

(vector-row fmul-f32-v {:priority 10, :requires (and v f),
    :key [fmul f32 scalable unmasked], :vtype {:sew 32},
    :emit (vfmul.vv ?d ?a ?b)})
(vector-row fmul-f32-scalar {:priority 0,
    :key [fmul f32 scalable unmasked],
    :emit (scalar-loop ?i ?n (store ?d ?i (mul.wrap (load ?a ?i) (load ?b ?i))))})

(vector-row fmul-f64-v {:priority 10, :requires (and v d),
    :key [fmul f64 scalable unmasked], :vtype {:sew 64},
    :emit (vfmul.vv ?d ?a ?b)})
(vector-row fmul-f64-scalar {:priority 0,
    :key [fmul f64 scalable unmasked],
    :emit (scalar-loop ?i ?n (store ?d ?i (mul.wrap (load ?a ?i) (load ?b ?i))))})

(vector-row mul-f32-v {:priority 10, :requires (and v f),
    :key [mul f32 scalable unmasked], :vtype {:sew 32},
    :emit (vfmul.vv ?d ?a ?b)})
(vector-row mul-f32-scalar {:priority 0,
    :key [mul f32 scalable unmasked],
    :emit (scalar-loop ?i ?n (store ?d ?i (mul.wrap (load ?a ?i) (load ?b ?i))))})

(vector-row mul-f64-v {:priority 10, :requires (and v d),
    :key [mul f64 scalable unmasked], :vtype {:sew 64},
    :emit (vfmul.vv ?d ?a ?b)})
(vector-row mul-f64-scalar {:priority 0,
    :key [mul f64 scalable unmasked],
    :emit (scalar-loop ?i ?n (store ?d ?i (mul.wrap (load ?a ?i) (load ?b ?i))))})

(vector-row fdiv-f32-v {:priority 10, :requires (and v f),
    :key [fdiv f32 scalable unmasked], :vtype {:sew 32},
    :emit (vfdiv.vv ?d ?a ?b)})
(vector-row fdiv-f32-scalar {:priority 0,
    :key [fdiv f32 scalable unmasked],
    :emit (scalar-loop ?i ?n (store ?d ?i (div (load ?a ?i) (load ?b ?i))))})

(vector-row fdiv-f64-v {:priority 10, :requires (and v d),
    :key [fdiv f64 scalable unmasked], :vtype {:sew 64},
    :emit (vfdiv.vv ?d ?a ?b)})
(vector-row fdiv-f64-scalar {:priority 0,
    :key [fdiv f64 scalable unmasked],
    :emit (scalar-loop ?i ?n (store ?d ?i (div (load ?a ?i) (load ?b ?i))))})

(vector-row div-f32-v {:priority 10, :requires (and v f),
    :key [div f32 scalable unmasked], :vtype {:sew 32},
    :emit (vfdiv.vv ?d ?a ?b)})
(vector-row div-f32-scalar {:priority 0,
    :key [div f32 scalable unmasked],
    :emit (scalar-loop ?i ?n (store ?d ?i (div (load ?a ?i) (load ?b ?i))))})

(vector-row div-f64-v {:priority 10, :requires (and v d),
    :key [div f64 scalable unmasked], :vtype {:sew 64},
    :emit (vfdiv.vv ?d ?a ?b)})
(vector-row div-f64-scalar {:priority 0,
    :key [div f64 scalable unmasked],
    :emit (scalar-loop ?i ?n (store ?d ?i (div (load ?a ?i) (load ?b ?i))))})

(vector-row fma-f32-v {:priority 10, :requires (and v f),
    :key [fma f32 scalable unmasked], :vtype {:sew 32},
    :emit [(vmv.v.v ?d ?c) (vfmacc.vv ?d ?a ?b)]})
(vector-row fma-f32-scalar {:priority 0,
    :key [fma f32 scalable unmasked],
    :emit
    (scalar-loop ?i ?n
      (store ?d ?i (add.wrap (mul.wrap (load ?a ?i) (load ?b ?i)) (load ?c ?i))))})

(vector-row fma-f64-v {:priority 10, :requires (and v d),
    :key [fma f64 scalable unmasked], :vtype {:sew 64},
    :emit [(vmv.v.v ?d ?c) (vfmacc.vv ?d ?a ?b)]})
(vector-row fma-f64-scalar {:priority 0,
    :key [fma f64 scalable unmasked],
    :emit
    (scalar-loop ?i ?n
      (store ?d ?i (add.wrap (mul.wrap (load ?a ?i) (load ?b ?i)) (load ?c ?i))))})

(vector-row fmin-f32-v {:priority 10, :requires (and v f),
    :key [fmin f32 scalable unmasked], :vtype {:sew 32},
    :emit (vfmin.vv ?d ?a ?b)})
(vector-row fmin-f32-scalar {:priority 0,
    :key [fmin f32 scalable unmasked],
    :emit
    (scalar-loop ?i ?n
      (store ?d ?i (select (lt (load ?a ?i) (load ?b ?i)) (load ?a ?i) (load ?b ?i))))})

(vector-row fmin-f64-v {:priority 10, :requires (and v d),
    :key [fmin f64 scalable unmasked], :vtype {:sew 64},
    :emit (vfmin.vv ?d ?a ?b)})
(vector-row fmin-f64-scalar {:priority 0,
    :key [fmin f64 scalable unmasked],
    :emit
    (scalar-loop ?i ?n
      (store ?d ?i (select (lt (load ?a ?i) (load ?b ?i)) (load ?a ?i) (load ?b ?i))))})

(vector-row fmax-f32-v {:priority 10, :requires (and v f),
    :key [fmax f32 scalable unmasked], :vtype {:sew 32},
    :emit (vfmax.vv ?d ?a ?b)})
(vector-row fmax-f32-scalar {:priority 0,
    :key [fmax f32 scalable unmasked],
    :emit
    (scalar-loop ?i ?n
      (store ?d ?i (select (gt (load ?a ?i) (load ?b ?i)) (load ?a ?i) (load ?b ?i))))})

(vector-row fmax-f64-v {:priority 10, :requires (and v d),
    :key [fmax f64 scalable unmasked], :vtype {:sew 64},
    :emit (vfmax.vv ?d ?a ?b)})
(vector-row fmax-f64-scalar {:priority 0,
    :key [fmax f64 scalable unmasked],
    :emit
    (scalar-loop ?i ?n
      (store ?d ?i (select (gt (load ?a ?i) (load ?b ?i)) (load ?a ?i) (load ?b ?i))))})
