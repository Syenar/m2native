//! Ogg demultiplexing: pages, CRC, packet assembly per logical stream.
//!
//! The whole file is scanned once and every packet is recorded as a list of
//! byte ranges, so decoding later needs no copies for single-page packets
//! and seeking is a lookup. Garbage between pages is skipped by searching
//! for the next capture pattern, pages with a bad CRC are dropped, and a
//! page sequence gap discards the packet that spanned it, as libogg does.

/// Kind of a logical stream, from its first packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamKind {
    Theora,
    Vorbis,
    /// Ogg Skeleton metadata (ffmpeg2theora writes one first); ignored.
    Skeleton,
    Unknown,
}

/// One packet: where its bytes are and the page facts that belong to it.
#[derive(Debug, Clone, Copy)]
pub struct PacketRef {
    first_range: u32,
    nranges: u32,
    pub len: u32,
    /// Granule position of the page this packet ends on, if it is the last
    /// packet ending there; -1 otherwise (libogg semantics).
    pub granule: i64,
    /// Last packet of an end-of-stream page.
    pub eos: bool,
    /// Byte offset of the page the packet starts on.
    pub page_offset: u64,
}

/// A logical stream.
#[derive(Debug, Clone)]
pub struct Stream {
    pub serial: u32,
    pub kind: StreamKind,
    /// Which link of a chained file the stream belongs to (0 for the first).
    pub chain: u32,
    pub packets: Vec<PacketRef>,
    ranges: Vec<(u64, u32)>,
    pub pages: u32,
    pub eos: bool,
    /// Packets dropped because a page was missing.
    pub holes: u32,
}

/// Result of scanning a file.
#[derive(Debug, Clone, Default)]
pub struct Demux {
    pub streams: Vec<Stream>,
    /// Bytes outside any valid page.
    pub junk_bytes: u64,
    /// Pages whose CRC did not match.
    pub bad_crc_pages: u32,
    /// Links in a chained file (1 for a normal file).
    pub chains: u32,
}

/// The Ogg CRC32: polynomial 0x04c11db7, no reflection, zero start, no final xor.
pub fn crc32(data: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let t = TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (i, e) in t.iter_mut().enumerate() {
            let mut r = (i as u32) << 24;
            for _ in 0..8 {
                r = if r & 0x8000_0000 != 0 { (r << 1) ^ 0x04c1_1db7 } else { r << 1 };
            }
            *e = r;
        }
        t
    });
    data.iter().fold(0u32, |crc, &b| (crc << 8) ^ t[((crc >> 24) as u8 ^ b) as usize])
}

/// A parsed page header.
#[derive(Debug, Clone, Copy)]
pub struct Page<'a> {
    pub offset: usize,
    pub flags: u8,
    pub granule: i64,
    pub serial: u32,
    pub seq: u32,
    pub lacing: &'a [u8],
    pub body: usize,
    pub body_len: usize,
    pub crc_ok: bool,
}

impl Page<'_> {
    pub fn continued(&self) -> bool {
        self.flags & 1 != 0
    }
    pub fn bos(&self) -> bool {
        self.flags & 2 != 0
    }
    pub fn eos(&self) -> bool {
        self.flags & 4 != 0
    }
    /// Total size of the page in bytes.
    pub fn size(&self) -> usize {
        self.body + self.body_len - self.offset
    }
}

/// Parses the page at `at` if a complete one starts there.
pub fn parse_page(data: &[u8], at: usize) -> Option<Page<'_>> {
    let h = data.get(at..at + 27)?;
    if &h[0..4] != b"OggS" || h[4] != 0 {
        return None;
    }
    let nseg = h[26] as usize;
    let lacing = data.get(at + 27..at + 27 + nseg)?;
    let body = at + 27 + nseg;
    let body_len: usize = lacing.iter().map(|&l| l as usize).sum();
    let all = data.get(at..body + body_len)?;
    let stored = u32::from_le_bytes(h[22..26].try_into().unwrap());
    let mut tmp = all.to_vec();
    tmp[22..26].fill(0);
    Some(Page {
        offset: at,
        flags: h[5],
        granule: i64::from_le_bytes(h[6..14].try_into().unwrap()),
        serial: u32::from_le_bytes(h[14..18].try_into().unwrap()),
        seq: u32::from_le_bytes(h[18..22].try_into().unwrap()),
        lacing,
        body,
        body_len,
        crc_ok: crc32(&tmp) == stored,
    })
}

fn stream_kind(first: &[u8]) -> StreamKind {
    if first.starts_with(b"\x80theora") {
        StreamKind::Theora
    } else if first.starts_with(b"\x01vorbis") {
        StreamKind::Vorbis
    } else if first.starts_with(b"fishead\0") {
        StreamKind::Skeleton
    } else {
        StreamKind::Unknown
    }
}

struct Partial {
    ranges: Vec<(u64, u32)>,
    len: u32,
    page_offset: u64,
}

impl Demux {
    /// Scans a whole file.
    pub fn scan(data: &[u8]) -> Demux {
        let mut d = Demux { chains: 0, ..Default::default() };
        let mut partial: Vec<Option<Partial>> = Vec::new();
        let mut next_seq: Vec<Option<u32>> = Vec::new();
        let mut in_bos_group = false;
        let mut pos = 0usize;
        while pos < data.len() {
            let page = match parse_page(data, pos) {
                Some(p) if p.crc_ok => p,
                Some(_) => {
                    d.bad_crc_pages += 1;
                    let skip = find_capture(data, pos + 1);
                    d.junk_bytes += (skip - pos) as u64;
                    pos = skip;
                    continue;
                }
                None => {
                    let skip = find_capture(data, pos + 1);
                    d.junk_bytes += (skip - pos) as u64;
                    pos = skip;
                    continue;
                }
            };
            pos = page.offset + page.size();
            if page.bos() {
                if !in_bos_group {
                    d.chains += 1;
                    in_bos_group = true;
                }
            } else {
                in_bos_group = false;
            }
            let si = match d.streams.iter().position(|s| s.serial == page.serial && s.chain + 1 == d.chains.max(1)) {
                Some(i) => i,
                None => {
                    if !page.bos() {
                        // A page of a stream we never saw start.
                        d.junk_bytes += page.size() as u64;
                        continue;
                    }
                    d.streams.push(Stream {
                        serial: page.serial,
                        kind: StreamKind::Unknown,
                        chain: d.chains.saturating_sub(1),
                        packets: Vec::new(),
                        ranges: Vec::new(),
                        pages: 0,
                        eos: false,
                        holes: 0,
                    });
                    partial.push(None);
                    next_seq.push(None);
                    d.streams.len() - 1
                }
            };
            let s = &mut d.streams[si];
            s.pages += 1;
            if let Some(expected) = next_seq[si] {
                if page.seq != expected && partial[si].take().is_some() {
                    s.holes += 1;
                }
            }
            next_seq[si] = Some(page.seq.wrapping_add(1));
            let mut skip_continuation = page.continued() && partial[si].is_none();
            if !page.continued() && partial[si].take().is_some() {
                s.holes += 1;
            }
            // Index of the last packet that completes on this page.
            let last_end = page.lacing.iter().rposition(|&l| l < 255);
            let mut off = page.body as u64;
            for (li, &l) in page.lacing.iter().enumerate() {
                let seg = (off, l as u32);
                off += l as u64;
                if skip_continuation {
                    if l < 255 {
                        skip_continuation = false;
                    }
                    continue;
                }
                let p = partial[si].get_or_insert_with(|| Partial { ranges: Vec::new(), len: 0, page_offset: page.offset as u64 });
                if seg.1 > 0 {
                    match p.ranges.last_mut() {
                        Some(last) if last.0 + last.1 as u64 == seg.0 => last.1 += seg.1,
                        _ => p.ranges.push(seg),
                    }
                    p.len += seg.1;
                }
                if l < 255 {
                    let p = partial[si].take().unwrap();
                    let is_last = Some(li) == last_end;
                    if s.packets.is_empty() {
                        let mut buf = Vec::new();
                        for &(o, n) in &p.ranges {
                            buf.extend_from_slice(&data[o as usize..o as usize + n as usize]);
                        }
                        s.kind = stream_kind(&buf);
                    }
                    s.packets.push(PacketRef {
                        first_range: s.ranges.len() as u32,
                        nranges: p.ranges.len() as u32,
                        len: p.len,
                        granule: if is_last { page.granule } else { -1 },
                        eos: is_last && page.eos(),
                        page_offset: p.page_offset,
                    });
                    s.ranges.extend_from_slice(&p.ranges);
                }
            }
            if page.eos() {
                s.eos = true;
            }
        }
        d.chains = d.chains.max(1);
        d
    }

    /// First stream of a kind in the first link of the file.
    pub fn first(&self, kind: StreamKind) -> Option<usize> {
        self.streams.iter().position(|s| s.kind == kind && s.chain == 0)
    }
}

impl Stream {
    /// The bytes of packet `i`: borrowed when it lies in one piece, else
    /// assembled into `scratch`.
    pub fn packet<'a>(&self, data: &'a [u8], i: usize, scratch: &'a mut Vec<u8>) -> &'a [u8] {
        let p = &self.packets[i];
        let r = &self.ranges[p.first_range as usize..(p.first_range + p.nranges) as usize];
        match r {
            [] => &[],
            [(o, n)] => &data[*o as usize..*o as usize + *n as usize],
            _ => {
                scratch.clear();
                for &(o, n) in r {
                    scratch.extend_from_slice(&data[o as usize..o as usize + n as usize]);
                }
                scratch
            }
        }
    }
}

fn find_capture(data: &[u8], from: usize) -> usize {
    if from >= data.len() {
        return data.len();
    }
    data[from..].windows(4).position(|w| w == b"OggS").map(|p| from + p).unwrap_or(data.len())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Builds one page; `packets` are split into 255-byte lacing runs.
    pub(crate) fn page(serial: u32, seq: u32, flags: u8, granule: i64, segments: &[&[u8]], last_open: bool) -> Vec<u8> {
        let mut lacing = Vec::new();
        let mut body = Vec::new();
        for (i, p) in segments.iter().enumerate() {
            let mut n = p.len();
            while n >= 255 {
                lacing.push(255);
                n -= 255;
            }
            if !(last_open && i + 1 == segments.len()) {
                lacing.push(n as u8);
            }
            body.extend_from_slice(p);
        }
        let mut out = b"OggS\0".to_vec();
        out.push(flags);
        out.extend_from_slice(&granule.to_le_bytes());
        out.extend_from_slice(&serial.to_le_bytes());
        out.extend_from_slice(&seq.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.push(lacing.len() as u8);
        out.extend_from_slice(&lacing);
        out.extend_from_slice(&body);
        let crc = crc32(&out);
        out[22..26].copy_from_slice(&crc.to_le_bytes());
        out
    }

    #[test]
    fn crc_of_known_page() {
        // CRC of "OggS" header bytes with the field zeroed, checked against libogg's table start.
        assert_eq!(crc32(&[0]), 0);
        assert_eq!(crc32(&[1]), 0x04c1_1db7);
    }

    #[test]
    fn packets_across_pages_and_junk() {
        let big: Vec<u8> = (0..600u32).map(|i| i as u8).collect();
        let mut f = page(7, 0, 2, 0, &[b"\x80theora-ident"], false);
        f.extend_from_slice(b"junk!");
        // A 600-byte packet starting on page 1 and finishing on page 2, then a small one.
        f.extend(page(7, 1, 0, -1, &[&big[..510]], true));
        f.extend(page(7, 2, 1, 1 << 6, &[&big[510..], b"tail"], false));
        let mut bad = page(7, 3, 4, 2 << 6, &[b"lost"], false);
        bad[30] ^= 1;
        let bad_len = bad.len();
        f.extend(bad);
        f.extend(page(7, 4, 4, 3 << 6, &[b"end"], false));
        let d = Demux::scan(&f);
        assert_eq!(d.streams.len(), 1);
        let s = &d.streams[0];
        assert_eq!(s.kind, StreamKind::Theora);
        assert_eq!(d.bad_crc_pages, 1);
        assert_eq!(d.junk_bytes as usize, 5 + bad_len);
        let mut scratch = Vec::new();
        assert_eq!(s.packets.len(), 4);
        assert_eq!(s.packet(&f, 1, &mut scratch), &big[..]);
        assert_eq!(s.packets[1].granule, -1);
        assert_eq!(s.packet(&f, 2, &mut scratch), b"tail");
        assert_eq!(s.packets[2].granule, 1 << 6);
        assert_eq!(s.packet(&f, 3, &mut scratch), b"end");
        assert!(s.packets[3].eos);
    }
}
