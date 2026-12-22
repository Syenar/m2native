//! Theora DCT token Huffman tables: read from the setup header, decoded with
//! a first-level lookup table and a tree walk for long codes.

use crate::bits::BitReader;

const LUT_BITS: u32 = 10;
const LEAF: u16 = 0x8000;
const LUT_LEAF: u32 = 1 << 31;

/// One of the 80 token tables of a setup header.
#[derive(Clone)]
pub(crate) struct HuffTable {
    /// Internal nodes; a child with [`LEAF`] set is a token, otherwise a node index.
    nodes: Vec<[u16; 2]>,
    /// Indexed by the next `LUT_BITS` bits: a leaf (`LUT_LEAF | len << 8 | token`)
    /// or the node to continue from after consuming `LUT_BITS` bits.
    lut: Vec<u32>,
}

impl std::fmt::Debug for HuffTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HuffTable({} nodes)", self.nodes.len())
    }
}

impl HuffTable {
    /// Reads one tree (spec 6.4.4): a 1 bit is a leaf followed by a 5-bit token,
    /// a 0 bit an internal node followed by its 0 and 1 subtrees. At most 32
    /// leaves and codes of at most 32 bits.
    pub fn read(br: &mut BitReader) -> Result<HuffTable, &'static str> {
        let mut nodes = Vec::new();
        let mut leaves = 0;
        let root = read_node(br, &mut nodes, 0, &mut leaves)?;
        let mut lut = vec![0u32; 1 << LUT_BITS];
        for (i, e) in lut.iter_mut().enumerate() {
            let mut node = root;
            let mut depth = 0;
            *e = loop {
                if node & LEAF != 0 {
                    break LUT_LEAF | depth << 8 | (node & 0x1f) as u32;
                }
                if depth == LUT_BITS {
                    break node as u32;
                }
                let bit = (i >> (LUT_BITS - 1 - depth)) & 1;
                node = nodes[node as usize][bit];
                depth += 1;
            };
        }
        if br.overrun() {
            return Err("setup header truncated in a Huffman table");
        }
        Ok(HuffTable { nodes, lut })
    }

    #[inline(always)]
    pub fn decode(&self, br: &mut BitReader) -> u32 {
        let e = self.lut[br.peek(LUT_BITS) as usize];
        if e & LUT_LEAF != 0 {
            br.skip((e >> 8) & 0xff);
            return e & 0xff;
        }
        br.skip(LUT_BITS);
        let mut node = e as u16;
        loop {
            let child = self.nodes[node as usize][br.read(1) as usize];
            if child & LEAF != 0 {
                return (child & 0x1f) as u32;
            }
            node = child;
        }
    }
}

fn read_node(br: &mut BitReader, nodes: &mut Vec<[u16; 2]>, depth: u32, leaves: &mut u32) -> Result<u16, &'static str> {
    if br.overrun() {
        return Err("setup header truncated in a Huffman table");
    }
    if br.bit() {
        *leaves += 1;
        if *leaves > 32 {
            return Err("Huffman table with more than 32 entries");
        }
        return Ok(LEAF | br.read(5) as u16);
    }
    if depth >= 32 {
        return Err("Huffman code longer than 32 bits");
    }
    let idx = nodes.len();
    nodes.push([0, 0]);
    let zero = read_node(br, nodes, depth + 1, leaves)?;
    let one = read_node(br, nodes, depth + 1, leaves)?;
    nodes[idx] = [zero, one];
    Ok(idx as u16)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Packs a bit string like "0101" into bytes, MSB first.
    fn pack(bits: &str) -> Vec<u8> {
        let mut out = vec![0u8; bits.len().div_ceil(8) + 8];
        for (i, c) in bits.chars().enumerate() {
            if c == '1' {
                out[i / 8] |= 0x80 >> (i % 8);
            }
        }
        out
    }

    #[test]
    fn decodes_short_and_long_codes() {
        let leaf = |t: u32| format!("1{t:05b}");
        // "0" -> 5, "10" -> 9, "110" -> 1, then a chain under "111" that is 10
        // internal nodes deep on its 0 side, with a leaf on every 1 side.
        let mut tree = String::from("0") + &leaf(5) + "0" + &leaf(9) + "0" + &leaf(1);
        tree += &"0".repeat(10);
        tree += &leaf(31); // "111" + "0" * 10, 13 bits
        tree += &leaf(2); // "111" + "0" * 9 + "1"
        for t in 11..=19 {
            tree += &leaf(t); // the 1 sides, deepest first; "1111" -> 19
        }
        let data = pack(&tree);
        let mut br = BitReader::new(&data);
        let h = HuffTable::read(&mut br).unwrap();
        assert_eq!(br.position(), tree.len());
        let msg = String::from("0") + "10" + "110" + "1110000000000" + "1110000000001" + "1111" + "0";
        let d = pack(&msg);
        let mut br = BitReader::new(&d);
        let got: Vec<u32> = (0..7).map(|_| h.decode(&mut br)).collect();
        assert_eq!(got, [5, 9, 1, 31, 2, 19, 5]);
        assert_eq!(br.position(), msg.len());
    }

    #[test]
    fn single_leaf_tree_uses_no_bits() {
        let data = pack("101010");
        let mut br = BitReader::new(&data);
        let h = HuffTable::read(&mut br).unwrap();
        let d = [0xffu8; 4];
        let mut br = BitReader::new(&d);
        assert_eq!(h.decode(&mut br), 10);
        assert_eq!(br.position(), 0);
    }
}
