;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(ns pool)

(def ^:const POOL_SIZE usize 4096)
(def ^:const POOL_SLOTS usize 4096)
(def ^:const POOL_BYTES usize 16777216)
(def ^:const POOL_NONE u64 #u64 18446744073709551615N)

(def ^:const REGION_TAG u32 #u32 2147483648)
(def ^:const REGION_SLOTS usize 256)
(def ^:const REGION_LARGEST usize 17179869184)

(def ^{:private true :mut true} pool_data (array u8 16777216) (make (array u8 16777216)))
(def ^{:private true :mut true} pool_used (array bool 4096) (make (array bool 4096)))
(def ^{:private true :mut true} pool_number (array u64 4096) (make (array u64 4096)))
(def ^{:private true :mut true} pool_length (array u16 4096) (make (array u16 4096)))
(def ^{:private true :mut true} pool_dirty (array bool 4096) (make (array bool 4096)))
(def ^{:private true :mut true} pool_in_use usize 0)
(def ^{:private true :mut true} pool_peak usize 0)

(def ^{:private true :mut true} reg_used (array bool 256) (make (array bool 256)))
(def ^{:private true :mut true} reg_ptr (array usize 256) (make (array usize 256)))
(def ^{:private true :mut true} reg_len (array usize 256) (make (array usize 256)))
(def ^{:private true :mut true} reg_map (array usize 256) (make (array usize 256)))
(def ^{:private true :mut true} reg_live usize 0)

(defn reg_mmap {:private true :naked true} [len usize] i64
  (asm []
    (addi a1 a0 0)
    (addi a0 zero 0)
    (addi a2 zero 3)
    (addi a3 zero 34)
    (addi a4 zero -1)
    (addi a5 zero 0)
    (addi a7 zero 222)
    (ecall)
    (jalr zero ra 0)))

(defn reg_munmap {:private true :naked true} [addr usize, len usize] i64
  (asm []
    (addi a7 zero 215)
    (ecall)
    (jalr zero ra 0)))

(defn reg_mremap {:private true :naked true} [old_addr usize, old_len usize, new_len usize] i64
  (asm []
    (addi a3 zero 1)
    (addi a4 zero 0)
    (addi a7 zero 216)
    (ecall)
    (jalr zero ra 0)))

(defn reg_round_pages {:private true} [n usize] usize
  (if (eq n 0)
    4096
    (and (add.wrap n 4095) (not (the usize 4095)))))

(defn claim [n usize] (option u32)
  (if (gt n POOL_SLOTS)
    (return (make (option u32))))
  (let [limit (the usize (sub.trap POOL_SLOTS n)),
      ^:mut start (the usize 0)]
    (unsafe {:safety "single-threaded Linux-user page pool"}
      (while (le start limit)
        (let [^:mut free (the usize 0)]
          (while (if (lt free n) (not (index pool_used (add.trap start free))) false)
            (set! free (add.trap free 1)))
          (if (eq free n)
            (begin
              (let [^:mut i (the usize 0)]
                (while (lt i n)
                  (let [idx (the usize (add.trap start i))]
                    (set! (index pool_used idx) true)
                    (set! (index pool_number idx) POOL_NONE)
                    (set! (index pool_length idx) 0)
                    (set! (index pool_dirty idx) false))
                  (set! i (add.trap i 1))))
              (set! pool_in_use (add.trap pool_in_use n))
              (if (gt pool_in_use pool_peak)
                (set! pool_peak pool_in_use))
              (return (make (option u32) (cast u32 start)))))
          (set! start (add.trap start (add.trap free 1)))))
      (make (option u32)))))

(defn release [slot u32, n usize] unit
  (let [base (the usize (cast usize slot)),
      ^:mut i (the usize 0)]
    (unsafe {:safety "single-threaded Linux-user page pool"}
      (while (lt i n)
        (let [idx (the usize (add.trap base i))]
          (if (lt idx POOL_SLOTS)
            (begin
              (set! (index pool_used idx) false)
              (set! (index pool_number idx) POOL_NONE)
              (set! (index pool_length idx) 0)
              (set! (index pool_dirty idx) false))))
        (set! i (add.trap i 1)))
      (if (ge pool_in_use n)
        (set! pool_in_use (sub.trap pool_in_use n))
        (set! pool_in_use 0))))
  unit)

(defn in_use [] usize
  (unsafe {:safety "single-threaded Linux-user page pool"}
    pool_in_use))

(defn peak [] usize
  (unsafe {:safety "single-threaded Linux-user page pool"}
    pool_peak))

(defn reset_peak [] unit
  (unsafe {:safety "single-threaded Linux-user page pool"}
    (set! pool_peak pool_in_use))
  unit)

(defn find [first u32, n u32, num u64] (option u32)
  (let [from (the usize (cast usize first)),
      cnt (the usize (cast usize n)),
      ^:mut i (the usize 0)]
    (unsafe {:safety "single-threaded Linux-user page pool"}
      (while (lt i cnt)
        (let [idx (the usize (add.trap from i))]
          (if (ge idx POOL_SLOTS)
            (return (make (option u32))))
          (if (if (index pool_used idx) (eq (index pool_number idx) num) false)
            (return (make (option u32) (cast u32 idx)))))
        (set! i (add.trap i 1)))
      (make (option u32)))))

(defn byte [slot u32, at usize] u8
  (if (ge slot REGION_TAG)
    (let [id (the usize (cast usize (sub.trap slot REGION_TAG)))]
      (if (ge id REGION_SLOTS)
        (return 0))
      (unsafe {:safety "single-threaded Linux-user mmap byte region"}
        (if (or (not (index reg_used id)) (ge at (index reg_len id)))
          (return 0))
        (let [p (the (ptr u8) (cast.ptr (ptr u8) (index reg_ptr id)))]
          (return (index p at))))))
  (let [off (the usize (add.trap (mul.trap (cast usize slot) POOL_SIZE) at))]
    (unsafe {:safety "single-threaded Linux-user page pool"}
      (index pool_data off))))

(defn set_byte [slot u32, at usize, value u8] unit
  (if (ge slot REGION_TAG)
    (let [id (the usize (cast usize (sub.trap slot REGION_TAG)))]
      (if (lt id REGION_SLOTS)
        (unsafe {:safety "single-threaded Linux-user mmap byte region"}
          (if (if (index reg_used id) (lt at (index reg_len id)) false)
            (let [p (the (ptr u8) (cast.ptr (ptr u8) (index reg_ptr id)))]
              (set! (index p at) value)))))
      (return unit)))
  (let [off (the usize (add.trap (mul.trap (cast usize slot) POOL_SIZE) at))]
    (unsafe {:safety "single-threaded Linux-user page pool"}
      (set! (index pool_data off) value)))
  unit)

(defn read [slot u32, at usize, into (slice-mut u8)] usize
  (if (ge slot REGION_TAG)
    (let [id (the usize (cast usize (sub.trap slot REGION_TAG)))]
      (if (ge id REGION_SLOTS)
        (return 0))
      (unsafe {:safety "single-threaded Linux-user mmap byte region"}
        (if (not (index reg_used id))
          (return 0))
        (let [rlen (the usize (index reg_len id))]
          (if (ge at rlen)
            (return 0))
          (let [avail (the usize (sub.trap rlen at)),
              n (the usize (if (lt (count into) avail) (count into) avail)),
              p (the (ptr u8) (cast.ptr (ptr u8) (index reg_ptr id))),
              ^:mut i (the usize 0)]
            (while (lt i n)
              (set! (index into i) (index p (add.trap at i)))
              (set! i (add.trap i 1)))
            (return n))))))
  (if (ge at POOL_SIZE)
    (return 0))
  (let [avail (the usize (sub.trap POOL_SIZE at)),
      n (the usize (if (lt (count into) avail) (count into) avail)),
      base (the usize (add.trap (mul.trap (cast usize slot) POOL_SIZE) at)),
      ^:mut i (the usize 0)]
    (unsafe {:safety "single-threaded Linux-user page pool"}
      (while (lt i n)
        (set! (index into i) (index pool_data (add.trap base i)))
        (set! i (add.trap i 1))))
    n))

(defn write [slot u32, at usize, from (slice u8)] usize
  (if (ge slot REGION_TAG)
    (let [id (the usize (cast usize (sub.trap slot REGION_TAG)))]
      (if (ge id REGION_SLOTS)
        (return 0))
      (unsafe {:safety "single-threaded Linux-user mmap byte region"}
        (if (not (index reg_used id))
          (return 0))
        (let [rlen (the usize (index reg_len id))]
          (if (ge at rlen)
            (return 0))
          (let [avail (the usize (sub.trap rlen at)),
              n (the usize (if (lt (count from) avail) (count from) avail)),
              p (the (ptr u8) (cast.ptr (ptr u8) (index reg_ptr id))),
              ^:mut i (the usize 0)]
            (while (lt i n)
              (set! (index p (add.trap at i)) (index from i))
              (set! i (add.trap i 1)))
            (return n))))))
  (if (ge at POOL_SIZE)
    (return 0))
  (let [avail (the usize (sub.trap POOL_SIZE at)),
      n (the usize (if (lt (count from) avail) (count from) avail)),
      base (the usize (add.trap (mul.trap (cast usize slot) POOL_SIZE) at)),
      ^:mut i (the usize 0)]
    (unsafe {:safety "single-threaded Linux-user page pool"}
      (while (lt i n)
        (set! (index pool_data (add.trap base i)) (index from i))
        (set! i (add.trap i 1))))
    n))

(defn write_dirty [slot u32, at usize, from (slice u8)] usize
  (let [n (the usize (write slot at from))]
    (if (lt slot REGION_TAG)
      (unsafe {:safety "single-threaded Linux-user page pool"}
        (set! (index pool_dirty (cast usize slot)) true)))
    n))

(defn pick_victim [first u32, count u32, start u32] (tuple u32 u32)
  (let [c (the u32 (if (eq count 0) 1 count)),
      chosen (the u32 (rem start c)),
      nxt (the u32 (rem (add.wrap chosen 1) c))]
    (make (tuple u32 u32) chosen nxt)))

(defn fill [slot u32, at usize, n usize, value u8] unit
  (if (ge slot REGION_TAG)
    (let [id (the usize (cast usize (sub.trap slot REGION_TAG)))]
      (if (lt id REGION_SLOTS)
        (unsafe {:safety "single-threaded Linux-user mmap byte region"}
          (if (index reg_used id)
            (let [rlen (the usize (index reg_len id))]
              (if (lt at rlen)
                (let [avail (the usize (sub.trap rlen at)),
                    total (the usize (if (lt n avail) n avail)),
                    p (the (ptr u8) (cast.ptr (ptr u8) (index reg_ptr id))),
                    ^:mut i (the usize 0)]
                  (while (lt i total)
                    (set! (index p (add.trap at i)) value)
                    (set! i (add.trap i 1)))))))))
      (return unit)))
  (if (ge at POOL_SIZE)
    (return unit))
  (let [avail (the usize (sub.trap POOL_SIZE at)),
      total (the usize (if (lt n avail) n avail)),
      base (the usize (add.trap (mul.trap (cast usize slot) POOL_SIZE) at)),
      ^:mut i (the usize 0)]
    (unsafe {:safety "single-threaded Linux-user page pool"}
      (while (lt i total)
        (set! (index pool_data (add.trap base i)) value)
        (set! i (add.trap i 1)))))
  unit)

(defn number [slot u32] u64
  (unsafe {:safety "single-threaded Linux-user page pool"}
    (index pool_number (cast usize slot))))

(defn set_number [slot u32, num u64] unit
  (unsafe {:safety "single-threaded Linux-user page pool"}
    (set! (index pool_number (cast usize slot)) num))
  unit)

(defn length [slot u32] usize
  (unsafe {:safety "single-threaded Linux-user page pool"}
    (cast usize (index pool_length (cast usize slot)))))

(defn set_length [slot u32, len usize] unit
  (unsafe {:safety "single-threaded Linux-user page pool"}
    (set! (index pool_length (cast usize slot)) (cast u16 len)))
  unit)

(defn dirty [slot u32] bool
  (unsafe {:safety "single-threaded Linux-user page pool"}
    (index pool_dirty (cast usize slot))))

(defn set_dirty [slot u32, flag bool] unit
  (unsafe {:safety "single-threaded Linux-user page pool"}
    (set! (index pool_dirty (cast usize slot)) flag))
  unit)

(defn create [sz usize] (option u32)
  (if (gt sz REGION_LARGEST)
    (return (make (option u32))))
  (unsafe {:safety "single-threaded Linux-user mmap byte region"}
    (let [^:mut id (the usize 0)]
      (while (lt id REGION_SLOTS)
        (if (not (index reg_used id))
          (let [map_sz (the usize (reg_round_pages sz)),
              mapped (the i64 (reg_mmap map_sz))]
            (if (le mapped 0)
              (return (make (option u32))))
            (set! (index reg_used id) true)
            (set! (index reg_ptr id) (cast usize mapped))
            (set! (index reg_len id) sz)
            (set! (index reg_map id) map_sz)
            (set! reg_live (add.trap reg_live 1))
            (return (make (option u32) (add.trap REGION_TAG (cast u32 id))))))
        (set! id (add.trap id 1)))
      (make (option u32)))))

(defn free [region u32] unit
  (if (lt region REGION_TAG)
    (return unit))
  (let [id (the usize (cast usize (sub.trap region REGION_TAG)))]
    (if (ge id REGION_SLOTS)
      (return unit))
    (unsafe {:safety "single-threaded Linux-user mmap byte region"}
      (if (index reg_used id)
        (let [addr (the usize (index reg_ptr id)),
            map_sz (the usize (index reg_map id))]
          (if (gt map_sz 0)
            (let [_ (the i64 (reg_munmap addr map_sz))]
              unit))
          (set! (index reg_used id) false)
          (set! (index reg_ptr id) 0)
          (set! (index reg_len id) 0)
          (set! (index reg_map id) 0)
          (if (gt reg_live 0)
            (set! reg_live (sub.trap reg_live 1)))))))
  unit)

(defn size [region u32] usize
  (if (lt region REGION_TAG)
    (return 0))
  (let [id (the usize (cast usize (sub.trap region REGION_TAG)))]
    (if (ge id REGION_SLOTS)
      (return 0))
    (unsafe {:safety "single-threaded Linux-user mmap byte region"}
      (if (index reg_used id)
        (index reg_len id)
        0))))

(defn grow [region u32, new_size usize] bool
  (if (or (lt region REGION_TAG) (gt new_size REGION_LARGEST))
    (return false))
  (let [id (the usize (cast usize (sub.trap region REGION_TAG)))]
    (if (ge id REGION_SLOTS)
      (return false))
    (unsafe {:safety "single-threaded Linux-user mmap byte region"}
      (if (not (index reg_used id))
        (return false))
      (let [old_len (the usize (index reg_len id)),
          old_addr (the usize (index reg_ptr id)),
          old_map (the usize (index reg_map id))]
        (if (le new_size old_len)
          (return true))
        (if (le new_size old_map)
          (begin
            (let [p (the (ptr u8) (cast.ptr (ptr u8) old_addr)),
                ^:mut i (the usize old_len)]
              (while (lt i new_size)
                (set! (index p i) 0)
                (set! i (add.trap i 1))))
            (set! (index reg_len id) new_size)
            (return true)))
        (let [new_map (the usize (reg_round_pages new_size)),
            remapped (the i64 (reg_mremap old_addr old_map new_map))]
          (if (le remapped 0)
            (return false))
          (let [new_addr (the usize (cast usize remapped)),
              p (the (ptr u8) (cast.ptr (ptr u8) new_addr)),
              ^:mut i (the usize old_len)]
            (while (if (lt i old_map) (lt i new_size) false)
              (set! (index p i) 0)
              (set! i (add.trap i 1)))
            (set! (index reg_ptr id) new_addr)
            (set! (index reg_len id) new_size)
            (set! (index reg_map id) new_map)
            true))))))

(defn live [] usize
  (unsafe {:safety "single-threaded Linux-user mmap byte region"}
    reg_live))

(defn copy_within [region u32, from usize, to usize, n usize] unit
  (if (lt region REGION_TAG)
    (return unit))
  (let [id (the usize (cast usize (sub.trap region REGION_TAG)))]
    (if (ge id REGION_SLOTS)
      (return unit))
    (unsafe {:safety "single-threaded Linux-user mmap byte region"}
      (if (not (index reg_used id))
        (return unit))
      (let [rlen (the usize (index reg_len id)),
          p (the (ptr u8) (cast.ptr (ptr u8) (index reg_ptr id)))]
        (if (or (gt from rlen) (gt to rlen))
          (return unit))
        (if (or (gt n (sub.trap rlen from)) (gt n (sub.trap rlen to)))
          (return unit))
        (if (lt to from)
          (let [^:mut i (the usize 0)]
            (while (lt i n)
              (set! (index p (add.trap to i)) (index p (add.trap from i)))
              (set! i (add.trap i 1))))
          (let [^:mut i (the usize n)]
            (while (gt i 0)
              (set! i (sub.trap i 1))
              (set! (index p (add.trap to i)) (index p (add.trap from i)))))))))
  unit)

(defn load [region u32, at usize, width usize] u64
  (if (or (lt region REGION_TAG) (gt width 8))
    (return #u64 0))
  (let [id (the usize (cast usize (sub.trap region REGION_TAG)))]
    (if (ge id REGION_SLOTS)
      (return #u64 0))
    (unsafe {:safety "single-threaded Linux-user mmap byte region"}
      (if (not (index reg_used id))
        (return #u64 0))
      (let [rlen (the usize (index reg_len id)),
          p (the (ptr u8) (cast.ptr (ptr u8) (index reg_ptr id)))]
        (if (or (gt at rlen) (gt width (sub.trap rlen at)))
          (return #u64 0))
        (let [^:mut v (the u64 #u64 0),
            ^:mut i (the usize 0)]
          (while (lt i width)
            (let [b (the u64 (cast u64 (index p (add.trap at i))))]
              (set! v (or v (shl.mask b (cast u32 (mul.trap i 8))))))
            (set! i (add.trap i 1)))
          v)))))

(defn store [region u32, at usize, width usize, value u64] unit
  (if (or (lt region REGION_TAG) (gt width 8))
    (return unit))
  (let [id (the usize (cast usize (sub.trap region REGION_TAG)))]
    (if (ge id REGION_SLOTS)
      (return unit))
    (unsafe {:safety "single-threaded Linux-user mmap byte region"}
      (if (not (index reg_used id))
        (return unit))
      (let [rlen (the usize (index reg_len id)),
          p (the (ptr u8) (cast.ptr (ptr u8) (index reg_ptr id)))]
        (if (or (gt at rlen) (gt width (sub.trap rlen at)))
          (return unit))
        (let [^:mut i (the usize 0)]
          (while (lt i width)
            (let [b (the u8 (cast u8 (shr.mask value (cast u32 (mul.trap i 8)))))]
              (set! (index p (add.trap at i)) b))
            (set! i (add.trap i 1)))))))
  unit)
