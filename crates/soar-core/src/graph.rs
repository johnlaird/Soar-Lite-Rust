//! Closure of a graph on identifiers (Lean `Soar/Graph.lean`: `closure`).

use std::collections::HashSet;

/// The identifiers reachable from `roots` along `succ` (at most `fuel` levels).
pub fn closure<F: Fn(u64) -> Vec<u64>>(succ: F, roots: &[u64], fuel: usize) -> HashSet<u64> {
    let mut seen: HashSet<u64> = roots.iter().copied().collect();
    let mut frontier: Vec<u64> = roots.to_vec();
    for _ in 0..fuel {
        let mut next = Vec::new();
        for &j in &frontier {
            for k in succ(j) {
                if seen.insert(k) {
                    next.push(k);
                }
            }
        }
        if next.is_empty() {
            break;
        }
        frontier = next;
    }
    seen
}
