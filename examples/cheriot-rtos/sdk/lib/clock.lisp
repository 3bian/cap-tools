;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(library clock_helpers
  {:shared-objects [{:name wall_clock_time, :size 24}]
    :sources ["{sdk}/lib/clock/clock-helpers.cc"]})

(compartment wall_clock
  {:needs [clock_helpers]
    :shared-objects [{:name wall_clock_time, :size 24}]
    :sources ["{sdk}/lib/clock/wall_clock.cc" "{sdk}/lib/unwind_error_handler/unwind.S"]})
