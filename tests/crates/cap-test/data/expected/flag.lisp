;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(case flag "cap-query unknown-flag" reject "--cap-no-such-flag")
(case flag "cap-query --source" accept "--source" value "FILE")
(case flag "cap-query --fix" accept "--fix" value "FILE")
