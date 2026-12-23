;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(library message_queue_library
  {:needs [freestanding compartment_helpers atomic4], :sources ["{sdk}/lib/queue/queue.cc"]})

(compartment message_queue
  {:needs [message_queue_library]
    :sources
    ["{sdk}/lib/queue/queue_compartment.cc" "{sdk}/lib/unwind_error_handler/unwind.S"]})
