(ns c.window)
(record Window [base u64, size u64])
(variant Error [Full [], Bad [0 u32]])
