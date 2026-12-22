//! MSB-first bit reader, the bit order of Theora packets.
//!
//! Reading past the end of the packet yields zero bits, the way libtheora's
//! packer does; [`BitReader::overrun`] tells the caller afterwards.

pub(crate) struct BitReader<'a> {
    data: &'a [u8],
    /// Next byte to load into the accumulator (may run past `data.len()`).
    pos: usize,
    /// Pending bits, left-aligned. Bits below `nbits` are either zero or the
    /// genuine following bits of the stream.
    acc: u64,
    nbits: u32,
}

impl<'a> BitReader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        BitReader { data, pos: 0, acc: 0, nbits: 0 }
    }

    #[inline(always)]
    fn refill(&mut self) {
        if self.pos + 8 <= self.data.len() {
            let v = u64::from_be_bytes(self.data[self.pos..self.pos + 8].try_into().unwrap());
            self.acc |= v >> self.nbits;
            let n = (63 - self.nbits) >> 3;
            self.pos += n as usize;
            self.nbits += n << 3;
        } else {
            while self.nbits <= 56 {
                let b = self.data.get(self.pos).copied().unwrap_or(0);
                self.pos += 1;
                self.acc |= (b as u64) << (56 - self.nbits);
                self.nbits += 8;
            }
        }
    }

    /// Reads `n` bits (0..=32) as an unsigned integer, first bit most significant.
    #[inline(always)]
    pub fn read(&mut self, n: u32) -> u32 {
        debug_assert!(n <= 32);
        if n == 0 {
            return 0;
        }
        if self.nbits < n {
            self.refill();
        }
        let v = (self.acc >> (64 - n)) as u32;
        self.acc <<= n;
        self.nbits -= n;
        v
    }

    #[inline(always)]
    pub fn bit(&mut self) -> bool {
        self.read(1) != 0
    }

    /// The next `n` bits (1..=32) without consuming them.
    #[inline(always)]
    pub fn peek(&mut self, n: u32) -> u32 {
        debug_assert!((1..=32).contains(&n));
        if self.nbits < n {
            self.refill();
        }
        (self.acc >> (64 - n)) as u32
    }

    #[inline(always)]
    pub fn skip(&mut self, n: u32) {
        debug_assert!(n <= 32);
        if n == 0 {
            return;
        }
        if self.nbits < n {
            self.refill();
        }
        self.acc <<= n;
        self.nbits -= n;
    }

    /// Bits consumed so far.
    pub fn position(&self) -> usize {
        self.pos * 8 - self.nbits as usize
    }

    /// True once more bits were consumed than the packet holds.
    pub fn overrun(&self) -> bool {
        self.position() > self.data.len() * 8
    }
}

/// Number of bits needed to store `v` (`ilog` of the Theora and Vorbis specs).
pub(crate) fn ilog(v: u32) -> u32 {
    32 - v.leading_zeros()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_msb_first_and_pads_with_zeros() {
        let data = [0b1010_0001u8, 0xff, 0x00, 0x80, 1, 2, 3, 4, 5, 6, 7];
        let mut br = BitReader::new(&data);
        assert_eq!(br.read(1), 1);
        assert_eq!(br.read(3), 0b010);
        assert_eq!(br.read(4), 0b0001);
        assert_eq!(br.peek(8), 0xff);
        assert_eq!(br.read(12), 0xff0);
        assert_eq!(br.read(4), 0);
        assert_eq!(br.read(32), 0x8001_0203);
        assert_eq!(br.read(32), 0x0405_0607);
        assert!(!br.overrun());
        assert_eq!(br.read(16), 0);
        assert!(br.overrun());
    }

    #[test]
    fn ilog_matches_spec() {
        assert_eq!([ilog(0), ilog(1), ilog(2), ilog(3), ilog(4), ilog(62), ilog(383)], [0, 1, 2, 2, 3, 6, 9]);
    }
}
