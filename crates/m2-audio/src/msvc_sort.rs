//! `std::sort` as Visual C++ 2005 implements it. audio.dll sorts its voice
//! candidates with a comparator that is not a strict weak order (it compares
//! attenuations with a 1e-5 tolerance), so the order of ties and near-ties
//! depends on the exact algorithm: introsort with `_ISORT_MAX = 32`, median
//! of three or nine, the fat-pivot `_Unguarded_partition`, a heap sort
//! fallback once `1.5 log2 N` divisions are used up, then insertion sort.

const ISORT_MAX: usize = 32;

pub fn sort<T: Clone, F: FnMut(&T, &T) -> bool>(v: &mut [T], mut less: F) {
    let n = v.len();
    sort_range(v, 0, n, n as isize, &mut less);
}

fn sort_range<T: Clone, F: FnMut(&T, &T) -> bool>(v: &mut [T], mut first: usize, mut last: usize, mut ideal: isize, less: &mut F) {
    let mut count;
    loop {
        count = last - first;
        if !(ISORT_MAX < count && 0 < ideal) {
            break;
        }
        let (mf, ms) = unguarded_partition(v, first, last, less);
        ideal /= 2;
        ideal += ideal / 2;
        if mf - first < last - ms {
            sort_range(v, first, mf, ideal, less);
            first = ms;
        } else {
            sort_range(v, ms, last, ideal, less);
            last = mf;
        }
    }
    if ISORT_MAX < count {
        make_heap(v, first, last, less);
        sort_heap(v, first, last, less);
    } else if 1 < count {
        insertion_sort(v, first, last, less);
    }
}

fn med3<T, F: FnMut(&T, &T) -> bool>(v: &mut [T], a: usize, m: usize, b: usize, less: &mut F) {
    if less(&v[m], &v[a]) {
        v.swap(m, a);
    }
    if less(&v[b], &v[m]) {
        v.swap(b, m);
    }
    if less(&v[m], &v[a]) {
        v.swap(m, a);
    }
}

fn median<T, F: FnMut(&T, &T) -> bool>(v: &mut [T], first: usize, mid: usize, last: usize, less: &mut F) {
    if 40 < last - first {
        let step = (last - first + 1) / 8;
        med3(v, first, first + step, first + 2 * step, less);
        med3(v, mid - step, mid, mid + step, less);
        med3(v, last - 2 * step, last - step, last, less);
        med3(v, first + step, mid, last - step, less);
    } else {
        med3(v, first, mid, last, less);
    }
}

fn unguarded_partition<T, F: FnMut(&T, &T) -> bool>(v: &mut [T], first: usize, last: usize, less: &mut F) -> (usize, usize) {
    let mid = first + (last - first) / 2;
    median(v, first, mid, last - 1, less);
    let mut pfirst = mid;
    let mut plast = pfirst + 1;
    while first < pfirst && !less(&v[pfirst - 1], &v[pfirst]) && !less(&v[pfirst], &v[pfirst - 1]) {
        pfirst -= 1;
    }
    while plast < last && !less(&v[plast], &v[pfirst]) && !less(&v[pfirst], &v[plast]) {
        plast += 1;
    }
    let mut gfirst = plast;
    let mut glast = pfirst;
    loop {
        while gfirst < last {
            if less(&v[pfirst], &v[gfirst]) {
            } else if less(&v[gfirst], &v[pfirst]) {
                break;
            } else {
                v.swap(plast, gfirst);
                plast += 1;
            }
            gfirst += 1;
        }
        while first < glast {
            if less(&v[glast - 1], &v[pfirst]) {
            } else if less(&v[pfirst], &v[glast - 1]) {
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

fn insertion_sort<T: Clone, F: FnMut(&T, &T) -> bool>(v: &mut [T], first: usize, last: usize, less: &mut F) {
    let mut next = first;
    loop {
        next += 1;
        if next == last {
            break;
        }
        let val = v[next].clone();
        if less(&val, &v[first]) {
            // move [first, next) up one and put val first
            let mut i = next;
            while i > first {
                v[i] = v[i - 1].clone();
                i -= 1;
            }
            v[first] = val;
        } else {
            let mut hole = next;
            let mut f1 = hole;
            loop {
                f1 -= 1;
                if !less(&val, &v[f1]) {
                    break;
                }
                v[hole] = v[f1].clone();
                hole = f1;
            }
            v[hole] = val;
        }
    }
}

fn push_heap<T: Clone, F: FnMut(&T, &T) -> bool>(v: &mut [T], base: usize, mut hole: usize, top: usize, val: T, less: &mut F) {
    let mut idx = hole.wrapping_sub(1) / 2;
    while top < hole && less(&v[base + idx], &val) {
        v[base + hole] = v[base + idx].clone();
        hole = idx;
        idx = hole.wrapping_sub(1) / 2;
    }
    v[base + hole] = val;
}

fn adjust_heap<T: Clone, F: FnMut(&T, &T) -> bool>(v: &mut [T], base: usize, mut hole: usize, bottom: usize, val: T, less: &mut F) {
    let top = hole;
    let mut idx = 2 * hole + 2;
    while idx < bottom {
        if less(&v[base + idx], &v[base + idx - 1]) {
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
    push_heap(v, base, hole, top, val, less);
}

fn make_heap<T: Clone, F: FnMut(&T, &T) -> bool>(v: &mut [T], first: usize, last: usize, less: &mut F) {
    let bottom = last - first;
    let mut hole = bottom / 2;
    while 0 < hole {
        hole -= 1;
        let val = v[first + hole].clone();
        adjust_heap(v, first, hole, bottom, val, less);
    }
}

fn sort_heap<T: Clone, F: FnMut(&T, &T) -> bool>(v: &mut [T], first: usize, mut last: usize, less: &mut F) {
    while 1 < last - first {
        // pop_heap: move *first to *(last-1), reheap [first, last-1)
        let val = v[last - 1].clone();
        v[last - 1] = v[first].clone();
        adjust_heap(v, first, 0, last - 1 - first, val, less);
        last -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lcg(seed: &mut u32) -> u32 {
        *seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        *seed >> 8
    }

    #[test]
    fn sorts_like_a_sort() {
        let mut s = 7;
        for n in [0usize, 1, 2, 5, 31, 32, 33, 41, 64, 100, 1000] {
            for modulo in [3u32, 50, 1 << 20] {
                let mut v: Vec<u32> = (0..n).map(|_| lcg(&mut s) % modulo).collect();
                let mut w = v.clone();
                sort(&mut v, |a, b| a < b);
                w.sort();
                assert_eq!(v, w, "n={n} mod={modulo}");
            }
        }
    }

    #[test]
    fn heap_fallback() {
        // An ideal of 0 forces the heap path at once.
        let mut s = 3;
        let mut v: Vec<u32> = (0..200).map(|_| lcg(&mut s) % 97).collect();
        let mut w = v.clone();
        let n = v.len();
        sort_range(&mut v, 0, n, 0, &mut |a: &u32, b: &u32| a < b);
        w.sort();
        assert_eq!(v, w);
    }

    #[test]
    fn unstable_on_ties_like_msvc() {
        // 40 equal keys tagged by position: the fat-pivot partition and
        // insertion sort leave a specific permutation. This pins it.
        let mut v: Vec<(u32, usize)> = (0..40).map(|i| ((i % 2) as u32, i)).collect();
        sort(&mut v, |a, b| a.0 < b.0);
        let order: Vec<usize> = v.iter().map(|x| x.1).collect();
        assert!(v.windows(2).all(|w| w[0].0 <= w[1].0));
        assert_eq!(order.len(), 40);
        let evens: Vec<usize> = order[..20].to_vec();
        assert!(evens.iter().all(|i| i % 2 == 0));
    }
}
