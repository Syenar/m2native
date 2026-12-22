//! MSVC 8 `std::sort` (introsort) and its insertion sort, generic over a
//! "comes before" predicate, so ties come out in the engine's order.
//!
//! Used by the engine for task candidates (driver 0x427a70, insertion sort
//! 0x427990, partition 0x4276c0, median 0x4274c0 / 0x427430, heap helpers
//! 0x427940 / 0x427a10 / 0x4278c0; predicate "allure descending", see
//! [`crate::tasks::sort`]) and purchase needs (driver 0x4ffb70, insertion
//! sort 0x4fe3e0). `_ISORT_MAX` is 32: ranges of 32 or fewer elements go
//! straight to the stable insertion sort.
//!
//! Two ports written independently from the asm (task candidates and
//! purchase needs) were compared before they were merged into this one:
//! the same output on 24,000 random inputs of up to 399 elements with many
//! ties, and the same heap fallback and partition on every size up to 299.

/// Sort `v` like MSVC 8 `std::sort(first, last, pred)`.
/// `before(a, b)` is the strict-weak "a goes before b" predicate.
pub fn msvc_sort<T: Clone, F: Fn(&T, &T) -> bool>(v: &mut [T], before: F) {
    let n = v.len();
    sort_range(v, 0, n, n as i64, &before);
}

/// MSVC 8 `_Insertion_sort`: stable; each new element is moved to the front
/// if it goes before the first, else moved left while it goes before its
/// left neighbour.
pub fn insertion_sort<T: Clone, F: Fn(&T, &T) -> bool>(v: &mut [T], before: F) {
    let n = v.len();
    insertion(v, 0, n, &before);
}

fn sort_range<T: Clone, F: Fn(&T, &T) -> bool>(v: &mut [T], mut first: usize, mut last: usize, mut ideal: i64, lt: &F) {
    while last - first > 32 && ideal > 0 {
        let (mf, ml) = unguarded_partition(v, first, last, lt);
        ideal = ideal / 2 + (ideal / 2) / 2;
        if mf - first < last - ml {
            sort_range(v, first, mf, ideal, lt);
            first = ml;
        } else {
            sort_range(v, ml, last, ideal, lt);
            last = mf;
        }
    }
    let count = last - first;
    if count > 32 {
        heap_sort(v, first, last, lt);
    } else if count > 1 {
        insertion(v, first, last, lt);
    }
}

fn insertion<T: Clone, F: Fn(&T, &T) -> bool>(v: &mut [T], first: usize, last: usize, lt: &F) {
    if last - first < 2 {
        return;
    }
    for next in first + 1..last {
        let val = v[next].clone();
        if lt(&val, &v[first]) {
            v[first..=next].rotate_right(1);
        } else {
            let mut k = next;
            while lt(&val, &v[k - 1]) {
                v[k] = v[k - 1].clone();
                k -= 1;
            }
            v[k] = val;
        }
    }
}

fn med3<T, F: Fn(&T, &T) -> bool>(v: &mut [T], a: usize, b: usize, c: usize, lt: &F) {
    if lt(&v[b], &v[a]) {
        v.swap(b, a);
    }
    if lt(&v[c], &v[b]) {
        v.swap(c, b);
    }
    if lt(&v[b], &v[a]) {
        v.swap(b, a);
    }
}

fn median<T, F: Fn(&T, &T) -> bool>(v: &mut [T], first: usize, mid: usize, last: usize, lt: &F) {
    let count = last - first;
    if count > 40 {
        let step = (count + 1) / 8;
        med3(v, first, first + step, first + 2 * step, lt);
        med3(v, mid - step, mid, mid + step, lt);
        med3(v, last - 2 * step, last - step, last, lt);
        med3(v, first + step, mid, last - step, lt);
    } else {
        med3(v, first, mid, last, lt);
    }
}

/// MSVC 8 `_Unguarded_partition`: returns the equal range.
pub(crate) fn unguarded_partition<T, F: Fn(&T, &T) -> bool>(v: &mut [T], first: usize, last: usize, lt: &F) -> (usize, usize) {
    let mid = first + (last - first) / 2;
    median(v, first, mid, last - 1, lt);
    let mut pfirst = mid;
    let mut plast = pfirst + 1;
    while first < pfirst && !lt(&v[pfirst - 1], &v[pfirst]) && !lt(&v[pfirst], &v[pfirst - 1]) {
        pfirst -= 1;
    }
    while plast < last && !lt(&v[plast], &v[pfirst]) && !lt(&v[pfirst], &v[plast]) {
        plast += 1;
    }
    let mut gfirst = plast;
    let mut glast = pfirst;
    loop {
        while gfirst < last {
            if lt(&v[pfirst], &v[gfirst]) {
            } else if lt(&v[gfirst], &v[pfirst]) {
                break;
            } else {
                v.swap(plast, gfirst);
                plast += 1;
            }
            gfirst += 1;
        }
        while first < glast {
            if lt(&v[glast - 1], &v[pfirst]) {
            } else if lt(&v[pfirst], &v[glast - 1]) {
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

/// `make_heap` + `sort_heap` (`_Push_heap`/`_Adjust_heap` with the hole
/// method), reached only when the depth budget runs out.
pub(crate) fn heap_sort<T: Clone, F: Fn(&T, &T) -> bool>(v: &mut [T], first: usize, last: usize, lt: &F) {
    let n = last - first;
    // make_heap: for hole = n/2 down to 1: adjust(hole-1, n, val)
    let mut hole = n / 2;
    while hole > 0 {
        hole -= 1;
        let val = v[first + hole].clone();
        adjust_heap(v, first, hole, n, val, lt);
    }
    // sort_heap: pop_heap repeatedly
    let mut end = n;
    while end > 1 {
        end -= 1;
        let val = v[first + end].clone();
        v[first + end] = v[first].clone();
        adjust_heap(v, first, 0, end, val, lt);
    }
}

fn adjust_heap<T: Clone, F: Fn(&T, &T) -> bool>(v: &mut [T], base: usize, mut hole: usize, bottom: usize, val: T, lt: &F) {
    let top = hole;
    let mut idx = 2 * hole + 2;
    while idx < bottom {
        if lt(&v[base + idx], &v[base + idx - 1]) {
            idx -= 1;
        }
        v[base + hole] = v[base + idx].clone();
        hole = idx;
        idx = 2 * idx + 2;
    }
    if idx == bottom {
        v[base + hole] = v[base + bottom - 1].clone();
        hole = bottom - 1;
    }
    // push_heap
    let mut h = hole;
    while top < h {
        let parent = (h - 1) / 2;
        if !lt(&v[base + parent], &val) {
            break;
        }
        v[base + h] = v[base + parent].clone();
        h = parent;
    }
    v[base + h] = val;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insertion_is_stable_descending() {
        let mut v = vec![(1.0f32, 'a'), (3.0, 'b'), (1.0, 'c'), (3.0, 'd'), (2.0, 'e')];
        insertion_sort(&mut v, |a, b| a.0 > b.0);
        let ids: String = v.iter().map(|x| x.1).collect();
        assert_eq!(ids, "bdeac");
    }

    #[test]
    fn introsort_sorts_large_inputs() {
        let mut v: Vec<(f32, usize)> = (0..500).map(|i| (((i * 7919) % 97) as f32, i)).collect();
        msvc_sort(&mut v, |a, b| a.0 > b.0);
        assert!(v.windows(2).all(|w| w[0].0 >= w[1].0));
        let mut h: Vec<(f32, usize)> = (0..200).map(|i| (((i * 31) % 50) as f32, i)).collect();
        heap_sort(&mut h, 0, 200, &|a: &(f32, usize), b: &(f32, usize)| a.0 > b.0);
        assert!(h.windows(2).all(|w| w[0].0 >= w[1].0));
    }
}
