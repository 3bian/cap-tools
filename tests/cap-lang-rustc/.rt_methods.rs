// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

struct Counter {
    count: u32,
}
impl Counter {

    const START: u32 = 0;

    fn new() -> Counter {
        Counter { count: Counter::START }
    }

    fn get(&self) -> u32 {
        self.count
    }

    fn bump(&mut self, by: u32) {
        self.count = (self.count + by)
    }

    fn into_count(self) -> u32 {
        self.count
    }
}

fn twice() -> u32 {
    let mut c: Counter = Counter::new();
    Counter::bump((&mut c), 1);
    Counter::bump((&mut c), 2);
    let n: u32 = Counter::get((&c));
    (n + Counter::into_count(c))
}
