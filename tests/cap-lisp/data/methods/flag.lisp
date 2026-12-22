(ns a.flag)
(record Flag [n u32])
(declare Flag.new {:const true} [n u32] Flag)
