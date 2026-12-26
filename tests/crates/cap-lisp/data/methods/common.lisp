(ns a.common)
(def ^:const C (array Flag 1) (make (array Flag 1) (Flag.new 1)))
(import a.flag [Flag])
