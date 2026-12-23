;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(vector-row add-i32-v {:priority 10, :requires v,
    :key [add i32 scalable unmasked], :vtype {:sew 32},
    :emit (vadd.vv ?d ?a ?b)})
(vector-row add-i32-scalar {:priority 0,
    :key [add i32 scalable unmasked],
    :emit (scalar-loop ?i ?n (store ?d ?i (add.wrap (load ?a ?i) (load ?b ?i))))})

(vector-row add-i64-v {:priority 10, :requires v,
    :key [add i64 scalable unmasked], :vtype {:sew 64},
    :emit (vadd.vv ?d ?a ?b)})
(vector-row add-i64-scalar {:priority 0,
    :key [add i64 scalable unmasked],
    :emit (scalar-loop ?i ?n (store ?d ?i (add.wrap (load ?a ?i) (load ?b ?i))))})

(vector-row sub-i32-v {:priority 10, :requires v,
    :key [sub i32 scalable unmasked], :vtype {:sew 32},
    :emit (vsub.vv ?d ?a ?b)})
(vector-row sub-i32-scalar {:priority 0,
    :key [sub i32 scalable unmasked],
    :emit (scalar-loop ?i ?n (store ?d ?i (sub.wrap (load ?a ?i) (load ?b ?i))))})

(vector-row mul-i32-v {:priority 10, :requires v,
    :key [mul i32 scalable unmasked], :vtype {:sew 32},
    :emit (vmul.vv ?d ?a ?b)})
(vector-row mul-i32-scalar {:priority 0,
    :key [mul i32 scalable unmasked],
    :emit (scalar-loop ?i ?n (store ?d ?i (mul.wrap (load ?a ?i) (load ?b ?i))))})

(vector-row and-i32-v {:priority 10, :requires v,
    :key [and i32 scalable unmasked], :vtype {:sew 32},
    :emit (vand.vv ?d ?a ?b)})
(vector-row and-i32-scalar {:priority 0,
    :key [and i32 scalable unmasked],
    :emit (scalar-loop ?i ?n (store ?d ?i (and (load ?a ?i) (load ?b ?i))))})

(vector-row or-i32-v {:priority 10, :requires v,
    :key [or i32 scalable unmasked], :vtype {:sew 32},
    :emit (vor.vv ?d ?a ?b)})
(vector-row or-i32-scalar {:priority 0,
    :key [or i32 scalable unmasked],
    :emit (scalar-loop ?i ?n (store ?d ?i (or (load ?a ?i) (load ?b ?i))))})

(vector-row xor-i32-v {:priority 10, :requires v,
    :key [xor i32 scalable unmasked], :vtype {:sew 32},
    :emit (vxor.vv ?d ?a ?b)})
(vector-row xor-i32-scalar {:priority 0,
    :key [xor i32 scalable unmasked],
    :emit (scalar-loop ?i ?n (store ?d ?i (xor (load ?a ?i) (load ?b ?i))))})

(vector-row not-i32-v {:priority 10, :requires v,
    :key [not i32 scalable unmasked], :vtype {:sew 32},
    :emit (vnot.v ?d ?a)})
(vector-row not-i32-scalar {:priority 0,
    :key [not i32 scalable unmasked],
    :emit (scalar-loop ?i ?n (store ?d ?i (not (load ?a ?i))))})
