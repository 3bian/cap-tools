//! Inherent methods: receivers by value, lease and write lease, an
//! associated function and constant, calls through `Self`.

pub struct Counter {
    count: u32,
}

impl Counter {
    pub const START: u32 = 0;

    pub fn new() -> Counter {
        Counter { count: Self::START }
    }

    pub fn get(&self) -> u32 {
        self.count
    }

    pub fn bump(&mut self, by: u32) {
        self.count = self.count + by;
    }

    pub fn into_count(self) -> u32 {
        self.count
    }
}

pub fn twice() -> u32 {
    let mut c = Counter::new();
    c.bump(1);
    c.bump(2);
    let n = c.get();
    n + c.into_count()
}
