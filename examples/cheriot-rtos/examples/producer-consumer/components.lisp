;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(compartment consumer {:sources ["{sdk}/../examples/06.producer-consumer/consumer.cc"]})

(compartment producer {:sources ["{sdk}/../examples/06.producer-consumer/producer.cc"]})
