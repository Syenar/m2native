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

const ISORT_MAX: usize = 32;

#[inline]
fn gt<T>(a: &(f32, T), b: &(f32, T)) -> bool {
    a.0 > b.0
}

/// Sort by descending score exactly as the exe does.
pub fn msvc_sort_desc<T: Copy>(v: &mut [(f32, T)]) {
    let n = v.len();
    sort_range(v, 0, n, n as isize);
}

fn sort_range<T: Copy>(v: &mut [(f32, T)], mut first: usize, mut last: usize, mut ideal: isize) {
    let mut count = last - first;
    while count > ISORT_MAX && ideal > 0 {
        let (mf, ml) = unguarded_partition(v, first, last);
        ideal = ideal / 2 + (ideal / 2) / 2;
        if mf - first < last - ml {
            sort_range(v, first, mf, ideal);
            first = ml;
        } else {
            sort_range(v, ml, last, ideal);
            last = mf;
        }
        count = last - first;
    }
    if count > ISORT_MAX {
        make_heap(v, first, last);
        sort_heap(v, first, last);
    } else if count > 1 {
        insertion_sort(v, first, last);
    }
}

fn med3<T: Copy>(v: &mut [(f32, T)], a: usize, m: usize, z: usize) {
    if gt(&v[m], &v[a]) {
        v.swap(m, a);
    }
    if gt(&v[z], &v[m]) {
        v.swap(z, m);
    }
    if gt(&v[m], &v[a]) {
        v.swap(m, a);
    }
}

/// 0x4274c0: `last` is the last element (inclusive).
fn median<T: Copy>(v: &mut [(f32, T)], first: usize, mid: usize, last: usize) {
    let span = last - first;
    if span > 40 {
        let step = (span + 1) / 8;
        med3(v, first, first + step, first + 2 * step);
        med3(v, mid - step, mid, mid + step);
        med3(v, last - 2 * step, last - step, last);
        med3(v, first + step, mid, last - step);
    } else {
        med3(v, first, mid, last);
    }
}

/// 0x4276c0: returns the range [pfirst, plast) of elements equal to the
/// pivot; greater elements end up before it, smaller after it.
fn unguarded_partition<T: Copy>(v: &mut [(f32, T)], first: usize, last: usize) -> (usize, usize) {
    let mid = first + (last - first) / 2;
    median(v, first, mid, last - 1);
    let mut pfirst = mid;
    let mut plast = pfirst + 1;
    while first < pfirst && !gt(&v[pfirst - 1], &v[pfirst]) && !gt(&v[pfirst], &v[pfirst - 1]) {
        pfirst -= 1;
    }
    while plast < last && !gt(&v[plast], &v[pfirst]) && !gt(&v[pfirst], &v[plast]) {
        plast += 1;
    }
    let mut gfirst = plast;
    let mut glast = pfirst;
    loop {
        while gfirst < last {
            if gt(&v[pfirst], &v[gfirst]) {
            } else if gt(&v[gfirst], &v[pfirst]) {
                break;
            } else {
                v.swap(plast, gfirst);
                plast += 1;
            }
            gfirst += 1;
        }
        while first < glast {
            if gt(&v[glast - 1], &v[pfirst]) {
            } else if gt(&v[pfirst], &v[glast - 1]) {
                break;
            } else {
                pfirst -= 1;
                v.swap(pfirst, glast - 1);
            }
            glast -= 1;
        }
        if glast == first && gfirst == last {
            return (pfirst, plast);
        }
        if glast == first {
            if plast != gfirst {
                v.swap(pfirst, plast);
            }
            plast += 1;
            v.swap(pfirst, gfirst);
            pfirst += 1;
            gfirst += 1;
        } else if gfirst == last {
            glast -= 1;
            pfirst -= 1;
            if glast != pfirst {
                v.swap(glast, pfirst);
            }
            plast -= 1;
            v.swap(pfirst, plast);
        } else {
            glast -= 1;
            v.swap(gfirst, glast);
            gfirst += 1;
        }
    }
}

/// 0x427990: element moves to the front if it beats the first, else it
/// sinks past every element it beats. Equal elements keep their order.
fn insertion_sort<T: Copy>(v: &mut [(f32, T)], first: usize, last: usize) {
    for next in first + 1..last {
        let val = v[next];
        if gt(&val, &v[first]) {
            v.copy_within(first..next, first + 1);
            v[first] = val;
        } else {
            let mut hole = next;
            while gt(&val, &v[hole - 1]) {
                v[hole] = v[hole - 1];
                hole -= 1;
            }
            v[hole] = val;
        }
    }
}

/// 0x4278c0 (`_Adjust_heap`) followed by 0x427570 (`_Push_heap`), indices
/// relative to `base`.
fn adjust_heap<T: Copy>(v: &mut [(f32, T)], base: usize, mut hole: usize, bottom: usize, val: (f32, T)) {
    let top = hole;
    let mut idx = 2 * hole + 2;
    while idx < bottom {
        if gt(&v[base + idx], &v[base + idx - 1]) {
            idx -= 1;
        }
        v[base + hole] = v[base + idx];
        hole = idx;
        idx = 2 * idx + 2;
    }
    if idx == bottom {
        v[base + hole] = v[base + bottom - 1];
        hole = bottom - 1;
    }
    // push
    while top < hole {
        let parent = (hole - 1) / 2;
        if !gt(&v[base + parent], &val) {
            break;
        }
        v[base + hole] = v[base + parent];
        hole = parent;
    }
    v[base + hole] = val;
}

fn make_heap<T: Copy>(v: &mut [(f32, T)], first: usize, last: usize) {
    let bottom = last - first;
    let mut hole = bottom / 2;
    while hole > 0 {
        hole -= 1;
        let val = v[first + hole];
        adjust_heap(v, first, hole, bottom, val);
    }
}

fn sort_heap<T: Copy>(v: &mut [(f32, T)], first: usize, mut last: usize) {
    while last - first > 1 {
        let val = v[last - 1];
        v[last - 1] = v[first];
        adjust_heap(v, first, 0, last - 1 - first, val);
        last -= 1;
    }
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
        sort_range(&mut v, 0, n, 0);
        assert!(v.windows(2).all(|w| w[0].0 >= w[1].0));
    }

    #[test]
    fn partition_hand_trace() {
        // 33 elements: a single 1.0 first, then 32 zeros. Median of three
        // (0, 16, 32) does not move anything, the equal run around the
        // middle grows to [1, 33), nothing is swapped: the order is kept.
        let mut v: Vec<(f32, usize)> = (0..33).map(|i| (if i == 0 { 1.0 } else { 0.0 }, i)).collect();
        assert_eq!(unguarded_partition(&mut v, 0, 33), (1, 33));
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
