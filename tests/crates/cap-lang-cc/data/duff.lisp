(ns stdin {:language :c})
(deftype long-long i64)
(deftype unsigned-long-long u64)
(deftype char u8)
(loc "<stdin>" 3 1)
(defn duff [to (ptr u8), from (ptr u8), c.count i32] unit
(let [^:mut to to]
(let [^:mut from from]
(let [^:mut n (the i32 (uninit i32))]
(tagbody
(loc "<stdin>" 4 3)
(set! n (div.trap (add.trap c.count (the i32 7)) (the i32 8)))
(loc "<stdin>" 5 3)
(switch (rem.trap c.count (the i32 8))
(case 0 (go sw.1.c1))
(case 7 (go sw.1.c2))
(case 6 (go sw.1.c3))
(case 5 (go sw.1.c4))
(case 4 (go sw.1.c5))
(case 3 (go sw.1.c6))
(case 2 (go sw.1.c7))
(case 1 (go sw.1.c8))
(default (go sw.1.end)))
(loc "<stdin>" 6 3)
sw.1.c1
loop.2.top
(begin (set! (deref to) (deref from)) (set! to (addr-of (index to (the isize 1)))) (set! from (addr-of (index from (the isize 1)))))
(loc "<stdin>" 7 3)
sw.1.c2
(begin (set! (deref to) (deref from)) (set! to (addr-of (index to (the isize 1)))) (set! from (addr-of (index from (the isize 1)))))
(loc "<stdin>" 8 3)
sw.1.c3
(begin (set! (deref to) (deref from)) (set! to (addr-of (index to (the isize 1)))) (set! from (addr-of (index from (the isize 1)))))
(loc "<stdin>" 9 3)
sw.1.c4
(begin (set! (deref to) (deref from)) (set! to (addr-of (index to (the isize 1)))) (set! from (addr-of (index from (the isize 1)))))
(loc "<stdin>" 10 3)
sw.1.c5
(begin (set! (deref to) (deref from)) (set! to (addr-of (index to (the isize 1)))) (set! from (addr-of (index from (the isize 1)))))
(loc "<stdin>" 11 3)
sw.1.c6
(begin (set! (deref to) (deref from)) (set! to (addr-of (index to (the isize 1)))) (set! from (addr-of (index from (the isize 1)))))
(loc "<stdin>" 12 3)
sw.1.c7
(begin (set! (deref to) (deref from)) (set! to (addr-of (index to (the isize 1)))) (set! from (addr-of (index from (the isize 1)))))
(loc "<stdin>" 13 3)
sw.1.c8
(begin (set! (deref to) (deref from)) (set! to (addr-of (index to (the isize 1)))) (set! from (addr-of (index from (the isize 1)))))
loop.3.next
(if (gt (begin (set! n (sub.trap n (the i32 1))) n) (the i32 0)) (go loop.2.top))
loop.4.end
sw.1.end)))))
(loc "<stdin>" 18 1)
(defn main [] i32
(loc "<stdin>" 19 3)
(let [^:mut from (the (array u8 13) (make (array u8 13) (the u8 104) (the u8 101) (the u8 108) (the u8 108) (the u8 111) (the u8 44) (the u8 32) (the u8 100) (the u8 117) (the u8 102) (the u8 102) (the u8 33) (the u8 0)))]
(loc "<stdin>" 20 3)
(let [^:mut to (the (array u8 13) (uninit (array u8 13)))]
(loc "<stdin>" 21 3)
(duff (addr-of (index to 0)) (addr-of (index from 0)) (the i32 13))
(loc "<stdin>" 22 3)
(let [^:mut sum (the i32 0)]
(loc "<stdin>" 23 3)
(begin
(let [^:mut i (the i32 0)] (while (lt i (the i32 13)) (begin (set! sum (add.trap sum (cast i32 (index to i))))) (set! i (add.trap i (the i32 1))))))
(loc "<stdin>" 25 3)
(return (rem.trap sum (the i32 256)))))))
