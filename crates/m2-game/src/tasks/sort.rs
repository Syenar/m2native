//! Port of the `std::sort` instance that ranks task candidates
//! (0x427a70, MSVC/Dinkumware introsort over 8-byte (f32 score, candidate)
//! pairs with the predicate `a.score > b.score`, so the result is sorted by
//! descending score).
//!
//! Pieces, all traced:
//! * driver 0x427a70: while more than 32 elements and the depth budget
//!   (initially the element count) is positive, partition, set
//!   budget = budget/2 + (budget/2)/2, recurse into the smaller side and loop
//!   on the larger; budget exhausted with more than 32 left: heap sort
//!   (make_heap 0x427940, sort_heap 0x427a10, adjust 0x4278c0, push 0x427570);
//!   otherwise insertion sort 0x427990 (moves with rotate 0x4275d0).
//! * partition 0x4276c0 (three-way "fat" partition around the median),
//!   median 0x4274c0 (median of nine when the span is more than 40, else
//!   median of three 0x427430).
//!
//! Equal scores keep their order in the insertion-sort range (up to 32
//! elements) but may be reordered by the partition step above that, which is
//! why the port follows the exe step by step. Comparisons are done on f32;
//! NaN compares false like the predicate (behaviour of the compiled code for
//! NaN is not checked, scores are not expected to be NaN).

#[inline]
fn gt<T>(a: &(f32, T), b: &(f32, T)) -> bool {
    a.0 > b.0
}

/// Sort by descending score exactly as the exe does ([`crate::sort`]).
pub fn msvc_sort_desc<T: Copy>(v: &mut [(f32, T)]) {
    crate::sort::msvc_sort(v, gt);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lcg(seed: &mut u32) -> u32 {
        *seed = seed.wrapping_mul(0x7FF8A3ED).wrapping_add(0x2AA01D31);
        *seed >> 8
    }

    fn check(mut v: Vec<(f32, usize)>) -> Vec<(f32, usize)> {
        let mut sorted = v.clone();
        msvc_sort_desc(&mut v);
        // a permutation, ordered by descending score
        let mut a: Vec<usize> = v.iter().map(|p| p.1).collect();
        a.sort();
        assert_eq!(a, (0..v.len()).collect::<Vec<_>>());
        assert!(v.windows(2).all(|w| w[0].0 >= w[1].0));
        sorted.sort_by(|x, y| y.0.partial_cmp(&x.0).unwrap());
        assert_eq!(sorted.iter().map(|p| p.0).collect::<Vec<_>>(), v.iter().map(|p| p.0).collect::<Vec<_>>());
        v
    }

    #[test]
    fn small_is_stable() {
        // insertion range: ties keep collection order
        let v = vec![(1.0, 0), (3.0, 1), (1.0, 2), (3.0, 3), (2.0, 4)];
        let r = check(v);
        assert_eq!(r.iter().map(|p| p.1).collect::<Vec<_>>(), [1, 3, 4, 0, 2]);
    }

    #[test]
    fn large_inputs_sorted() {
        let mut seed = 12345u32;
        for n in [33usize, 40, 41, 64, 100, 257, 1000] {
            for keys in [3u32, 10, 1000] {
                let v: Vec<(f32, usize)> = (0..n).map(|i| ((lcg(&mut seed) % keys) as f32, i)).collect();
                check(v);
            }
        }
    }

    #[test]
    fn heap_fallback_sorted() {
        // drive the depth budget to zero directly
        let mut seed = 7u32;
        let mut v: Vec<(f32, usize)> = (0..200).map(|i| ((lcg(&mut seed) % 50) as f32, i)).collect();
        let n = v.len();
        crate::sort::heap_sort(&mut v, 0, n, &gt);
        assert!(v.windows(2).all(|w| w[0].0 >= w[1].0));
    }

    #[test]
    fn partition_hand_trace() {
        // 33 elements: a single 1.0 first, then 32 zeros. Median of three
        // (0, 16, 32) does not move anything, the equal run around the
        // middle grows to [1, 33), nothing is swapped: the order is kept.
        let mut v: Vec<(f32, usize)> = (0..33).map(|i| (if i == 0 { 1.0 } else { 0.0 }, i)).collect();
        assert_eq!(crate::sort::unguarded_partition(&mut v, 0, 33, &gt), (1, 33));
        msvc_sort_desc(&mut v);
        assert_eq!(v.iter().map(|p| p.1).collect::<Vec<_>>(), (0..33).collect::<Vec<_>>());
        // 33 elements: zeros with a single 1.0 at the end (hand trace).
        // Median of three on (0, 16, 32) swaps 32<->16 then 16<->0, so the
        // 1.0 is first, zero #0 sits at 16 and zero #16 at the end. The
        // equal run is then [1, 33) and nothing else moves: ties reordered.
        let mut v: Vec<(f32, usize)> = (0..33).map(|i| (if i == 32 { 1.0 } else { 0.0 }, i)).collect();
        msvc_sort_desc(&mut v);
        let mut want: Vec<usize> = vec![32];
        want.extend(1..16);
        want.push(0);
        want.extend(17..32);
        want.push(16);
        assert_eq!(v.iter().map(|p| p.1).collect::<Vec<_>>(), want);
    }
}
