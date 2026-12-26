// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT
//
// Cycle-memoizing, fuel-bounded reachability and weighted-path fold combinators
// over directed fact graphs (`calls`, `cfg_edge`, compartment call graphs)
// without introducing general Turing-complete recursion (QRY-005 / ASM-018).

pub const MAX_NODES: usize = 128;
pub const MAX_EDGES: usize = 512;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Edge {
    pub from: usize,
    pub to: usize,
    pub weight: u64,
    pub secondary_weight: u64,
    pub flag: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Reachability {
    pub reached: [bool; MAX_NODES],
    pub count: usize,
    pub steps_used: u32,
    pub cycle_detected: bool,
    pub fuel_exhausted: bool,
    pub flag_reached: bool,
    pub indirect_call_reached: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PathFold {
    pub max_weight: u64,
    pub max_secondary: u64,
    pub steps_used: u32,
    pub cycle_detected: bool,
    pub fuel_exhausted: bool,
    pub flag_on_path: bool,
}

pub struct Graph {
    pub node_count: usize,
    pub edges: [Edge; MAX_EDGES],
    pub edge_count: usize,
    pub node_weight: [u64; MAX_NODES],
    pub node_secondary: [u64; MAX_NODES],
    pub node_flag: [bool; MAX_NODES],
    pub has_indirect_call: [bool; MAX_NODES],
    pub is_callback_target: [bool; MAX_NODES],
}

impl Graph {
    pub fn new(node_count: usize) -> Graph {
        let count = if node_count > MAX_NODES {
            MAX_NODES
        } else {
            node_count
        };
        Graph {
            node_count: count,
            edges: [Edge {
                from: 0,
                to: 0,
                weight: 0,
                secondary_weight: 0,
                flag: false,
            }; MAX_EDGES],
            edge_count: 0,
            node_weight: [0; MAX_NODES],
            node_secondary: [0; MAX_NODES],
            node_flag: [false; MAX_NODES],
            has_indirect_call: [false; MAX_NODES],
            is_callback_target: [false; MAX_NODES],
        }
    }

    /// Conservatively register an indirect function-pointer / `__cheri_callback` call site
    /// at `node` so reachability expands to all callback targets and flags `indirect_call_reached`
    /// (QRY-005 / ASM-018 task 1.4: never silently drop indirect call paths).
    pub fn mark_indirect_call(&mut self, node: usize) {
        if node < self.node_count {
            self.has_indirect_call[node] = true;
        }
    }

    pub fn mark_callback_target(&mut self, node: usize) {
        if node < self.node_count {
            self.is_callback_target[node] = true;
        }
    }

    pub fn set_node(&mut self, id: usize, weight: u64, secondary: u64, flag: bool) -> bool {
        if id >= self.node_count {
            return false;
        }
        self.node_weight[id] = weight;
        self.node_secondary[id] = secondary;
        self.node_flag[id] = flag;
        true
    }

    pub fn add_edge(
        &mut self,
        from: usize,
        to: usize,
        weight: u64,
        secondary_weight: u64,
        flag: bool,
    ) -> bool {
        if from >= self.node_count || to >= self.node_count || self.edge_count >= MAX_EDGES {
            return false;
        }
        self.edges[self.edge_count] = Edge {
            from,
            to,
            weight,
            secondary_weight,
            flag,
        };
        self.edge_count += 1;
        true
    }

    /// Cycle-memoizing, fuel-bounded BFS reachability from `start`.
    /// Guaranteed to terminate in at most `fuel` edge relaxations.
    pub fn reachable(&self, start: usize, fuel: u32) -> Reachability {
        let mut out = Reachability {
            reached: [false; MAX_NODES],
            count: 0,
            steps_used: 0,
            cycle_detected: false,
            fuel_exhausted: false,
            flag_reached: false,
            indirect_call_reached: false,
        };
        if start >= self.node_count {
            return out;
        }
        let mut queue = [0usize; MAX_NODES];
        let mut head = 0usize;
        let mut tail = 0usize;
        out.reached[start] = true;
        out.count = 1;
        out.flag_reached = self.node_flag[start];
        out.indirect_call_reached = self.has_indirect_call[start];
        queue[tail] = start;
        tail += 1;

        while head < tail {
            let u = queue[head];
            head += 1;
            if self.has_indirect_call[u] {
                out.indirect_call_reached = true;
                let mut cb = 0;
                while cb < self.node_count {
                    if self.is_callback_target[cb] && !out.reached[cb] {
                        if out.steps_used >= fuel {
                            out.fuel_exhausted = true;
                            return out;
                        }
                        out.steps_used += 1;
                        out.reached[cb] = true;
                        out.count += 1;
                        if self.node_flag[cb] {
                            out.flag_reached = true;
                        }
                        if tail < MAX_NODES {
                            queue[tail] = cb;
                            tail += 1;
                        }
                    }
                    cb += 1;
                }
            }
            let mut e = 0usize;
            while e < self.edge_count {
                if self.edges[e].from == u {
                    if out.steps_used >= fuel {
                        out.fuel_exhausted = true;
                        return out;
                    }
                    out.steps_used += 1;
                    let v = self.edges[e].to;
                    if self.edges[e].flag || self.node_flag[v] {
                        out.flag_reached = true;
                    }
                    if out.reached[v] {
                        out.cycle_detected = true;
                    } else {
                        out.reached[v] = true;
                        out.count += 1;
                        if tail < MAX_NODES {
                            queue[tail] = v;
                            tail += 1;
                        }
                    }
                }
                e += 1;
            }
        }
        out
    }

    /// Fuel-bounded, simple-path weighted fold (e.g. cumulative stack bytes +
    /// trusted-stack frames along all cycle-free call chains from `start`).
    /// Back-edges on the active recursion stack are memoized as cycles without
    /// infinite looping.
    pub fn max_weighted_path(&self, start: usize, fuel: u32) -> PathFold {
        let mut out = PathFold {
            max_weight: 0,
            max_secondary: 0,
            steps_used: 0,
            cycle_detected: false,
            fuel_exhausted: false,
            flag_on_path: false,
        };
        if start >= self.node_count {
            return out;
        }
        let mut on_stack = [false; MAX_NODES];
        let mut stack_node = [0usize; MAX_NODES];
        let mut stack_edge = [0usize; MAX_NODES];
        let mut stack_w = [0u64; MAX_NODES];
        let mut stack_s = [0u64; MAX_NODES];
        let mut stack_f = [false; MAX_NODES];
        on_stack[start] = true;
        stack_node[0] = start;
        stack_edge[0] = 0;
        stack_w[0] = self.node_weight[start];
        stack_s[0] = self.node_secondary[start];
        stack_f[0] = self.node_flag[start];
        out.max_weight = stack_w[0];
        out.max_secondary = stack_s[0];
        out.flag_on_path = stack_f[0];
        let mut sp = 1usize;

        while sp > 0 {
            let top = sp - 1;
            let u = stack_node[top];
            let mut e = stack_edge[top];
            let mut pushed = false;
            while e < self.edge_count {
                let cur = self.edges[e];
                e += 1;
                if cur.from != u {
                    continue;
                }
                if out.steps_used >= fuel {
                    out.fuel_exhausted = true;
                    return out;
                }
                out.steps_used += 1;
                let v = cur.to;
                if on_stack[v] {
                    out.cycle_detected = true;
                    continue;
                }
                if sp >= MAX_NODES {
                    out.fuel_exhausted = true;
                    return out;
                }
                let nw = stack_w[top]
                    .saturating_add(cur.weight)
                    .saturating_add(self.node_weight[v]);
                let ns = stack_s[top]
                    .saturating_add(cur.secondary_weight)
                    .saturating_add(self.node_secondary[v]);
                let nf = stack_f[top] || cur.flag || self.node_flag[v];
                if nw > out.max_weight {
                    out.max_weight = nw;
                }
                if ns > out.max_secondary {
                    out.max_secondary = ns;
                }
                if nf {
                    out.flag_on_path = true;
                }
                stack_edge[top] = e;
                on_stack[v] = true;
                stack_node[sp] = v;
                stack_edge[sp] = 0;
                stack_w[sp] = nw;
                stack_s[sp] = ns;
                stack_f[sp] = nf;
                sp += 1;
                pushed = true;
                break;
            }
            if !pushed {
                on_stack[u] = false;
                sp -= 1;
            }
        }
        out
    }
}
