//! A set of numbers, stored as ranges.

use std::collections::BTreeMap;
use std::ops::Range;

/// Ranges never overlap and never touch: 0..4 and 4..8 are stored as 0..8.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IntervalSet {
    ends: BTreeMap<u64, u64>, // start -> end
}

impl IntervalSet {
    pub fn insert(&mut self, range: Range<u64>) {
        if range.is_empty() {
            return;
        }
        let Range { mut start, mut end } = range;
        // Take out everything that overlaps or touches, and grow to cover it.
        while let Some((&s, &e)) = self.ends.range(..=end).next_back() {
            if e < start {
                break;
            }
            self.ends.remove(&s);
            start = start.min(s);
            end = end.max(e);
        }
        self.ends.insert(start, end);
    }

    /// The first part of `range` that isn't in the set.
    pub fn first_gap(&self, range: Range<u64>) -> Option<Range<u64>> {
        if range.is_empty() {
            return None;
        }
        let start = match self.ends.range(..=range.start).next_back() {
            Some((_, &e)) if e >= range.end => return None,
            Some((_, &e)) => e.max(range.start),
            None => range.start,
        };
        let end = self
            .ends
            .range(start..range.end)
            .next()
            .map_or(range.end, |(&s, _)| s);
        Some(start..end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_neighbors() {
        let mut set = IntervalSet::default();
        set.insert(0..16);
        set.insert(32..48);
        assert_eq!(set.first_gap(0..48), Some(16..32));
        set.insert(16..32);
        assert_eq!(set.ends.len(), 1);
        assert_eq!(set.first_gap(0..48), None);
        assert_eq!(set.first_gap(40..50), Some(48..50));
    }

    #[test]
    fn agrees_with_plain_booleans() {
        let mut state = 1u64;
        let mut random = |limit: u64| {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (state >> 33) % limit
        };
        for _ in 0..2_000 {
            let mut set = IntervalSet::default();
            let mut simple = [false; 40];
            for _ in 0..8 {
                let start = random(40);
                let end = start + random(41 - start);
                set.insert(start..end);
                simple[start as usize..end as usize].fill(true);

                let (from, to) = (random(20), 20 + random(21));
                let gap = (from..to).find(|&i| !simple[i as usize]);
                assert_eq!(set.first_gap(from..to).map(|g| g.start), gap);
            }
            let touching = set.ends.values().any(|e| set.ends.contains_key(e));
            assert!(!touching);
        }
    }
}
