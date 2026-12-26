(ns d)
(record T [y u64])
(declare T.get [self (lease read T)] u32)
