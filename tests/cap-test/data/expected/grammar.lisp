;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(case grammar "tiny:start/1" accept "7")
(case grammar "tiny:start/1.1" accept "7 7")
(case grammar "tiny:item/1" accept "( a )")
(case grammar "tiny:item/1" reject "a )")
(case grammar "tiny:item/2" accept "7")
(case grammar "tiny:item/3" accept "' 7")
(case grammar "tiny:name/1" accept "( a )")
(case grammar "tiny:name/1.1" accept "( a a )")
