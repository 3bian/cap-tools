(ns a.flag)
(record Flag [n u32, k u8])
(def ^:const C (array Flag 2) (make (array Flag 2) (make Flag {:n 30, :k 1}) (make Flag {:n 2, :k 9})))
(declare first [] u32)
