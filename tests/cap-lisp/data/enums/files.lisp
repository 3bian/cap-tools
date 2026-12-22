(ns files)
(record File [index u32])
(def ^:const File.ERROR File (make File {:index 2}))
(def ^:const File.LIMIT u32 9)
