//! Localized strings: the compiled table `locdata.md` and loose
//! `*.loctable.xml` files.
//!
//! `locdata.md` is a memory image written by the data compiler. Majesty2.exe
//! reads it in one call (loader at 0x774e10): the magic `mdmp`, the version
//! 0x000ffa07, then 0x2d3810 bytes copied over the table object, after which
//! 0x774950 and 0x777a60 turn stored offsets back into pointers. Layout of
//! the image (offsets from its start):
//!
//! * `+0` code page of the text (1252 for the English install),
//! * `+4` row count, `+8` rows of 16 bytes: key string id, table pointer,
//!   value string id, table pointer (the pointers are stored as 0),
//! * `+0x3c008` the string table: bucket count, then buckets of 0x58 bytes,
//!   each a count and up to seven items {offset, length, row or -1}; item
//!   offsets are relative to the string table start.
//!
//! A string id names bucket `id % buckets` and item `id / buckets`. Keys are
//! stored upper case with their `#`, so lookups upper-case the key.

use std::collections::HashMap;

use crate::xml;

/// Why a localization file could not be read.
#[derive(Debug, thiserror::Error)]
pub enum LocError {
    #[error("not a locdata image (magic {0:?})")]
    Magic([u8; 4]),
    #[error("locdata version {0:#x}, expected 0xffa07")]
    Version(u32),
    #[error("locdata truncated at {0:#x}")]
    Truncated(usize),
    #[error("locdata string id {0} out of range")]
    BadId(u32),
}

/// Image size copied by the loader (0x774e10).
pub const LOCDATA_IMAGE_SIZE: usize = 0x2d3810;
const VERSION: u32 = 0x000f_fa07;
const ROWS_AT: usize = 8;
const STRINGS_AT: usize = 0x3c008;
const BUCKET: usize = 0x58;

/// Key to text table. Keys are stored upper case, without changes otherwise.
#[derive(Debug, Clone, Default)]
pub struct Localization {
    pub codepage: u32,
    entries: HashMap<String, String>,
}

impl Localization {
    /// The install's strings: `locdata.md`, then the loose
    /// `localization/*.loctable.xml` tables with the columns of
    /// `loccolumns.xml`.
    pub fn load(vfs: &m2_vfs::Vfs) -> Result<Localization, crate::skin::SkinError> {
        let mut loc = match vfs.read("locdata.md") {
            Ok(d) => Localization::from_locdata(&d).map_err(|e| crate::skin::SkinError::Bad("locdata.md".into(), e.to_string()))?,
            Err(_) => Localization::default(),
        };
        let (mut kc, mut vc) = (1, 5);
        if let Ok(cols) = vfs.read("loccolumns.xml").map_err(|_| ()).and_then(|d| xml::parse(&d).map_err(|_| ())) {
            if let Some(lc) = cols.child("LocalizationColumns") {
                kc = lc.text_of("i_key").and_then(|v| v.parse().ok()).unwrap_or(kc);
                vc = lc.text_of("i_value").and_then(|v| v.parse().ok()).unwrap_or(vc);
            }
        }
        let tables: Vec<String> = vfs.names().into_iter().filter(|n| n.starts_with("localization/") && n.ends_with(".loctable.xml")).map(str::to_owned).collect();
        for t in tables {
            if let Ok(d) = vfs.read(&t) {
                loc.add_loctable(&d, kc, vc);
            }
        }
        Ok(loc)
    }

    /// Parse `locdata.md`.
    pub fn from_locdata(data: &[u8]) -> Result<Localization, LocError> {
        let u32_at = |o: usize| -> Result<u32, LocError> {
            data.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).ok_or(LocError::Truncated(o))
        };
        let magic: [u8; 4] = data.get(..4).ok_or(LocError::Truncated(0))?.try_into().unwrap();
        if &magic != b"mdmp" {
            return Err(LocError::Magic(magic));
        }
        let version = u32_at(4)?;
        if version != VERSION {
            return Err(LocError::Version(version));
        }
        let img = 8; // file offset of the image
        let codepage = u32_at(img)?;
        let rows = u32_at(img + 4)? as usize;
        let strings = img + STRINGS_AT;
        let buckets = u32_at(strings)? as usize;
        let text = |id: u32| -> Result<String, LocError> {
            if buckets == 0 {
                return Err(LocError::BadId(id));
            }
            let (b, i) = (id as usize % buckets, id as usize / buckets);
            let at = strings + 4 + b * BUCKET;
            if i >= u32_at(at)? as usize || i >= 7 {
                return Err(LocError::BadId(id));
            }
            let off = u32_at(at + 4 + 12 * i)? as usize;
            let len = u32_at(at + 8 + 12 * i)? as usize;
            let s = strings + off;
            let raw = data.get(s..s + len).ok_or(LocError::Truncated(s))?;
            Ok(decode(raw, codepage))
        };
        let mut entries = HashMap::with_capacity(rows);
        for r in 0..rows {
            let o = img + ROWS_AT + r * 16;
            let key = text(u32_at(o)?)?;
            let value = text(u32_at(o + 8)?)?;
            entries.insert(key.to_uppercase(), value);
        }
        Ok(Localization { codepage, entries })
    }

    /// Add or replace entries from a `*.loctable.xml` file, using the key
    /// and value columns of `loccolumns.xml` (1 and 5 in the shipped file).
    pub fn add_loctable(&mut self, data: &[u8], key_col: usize, value_col: usize) -> usize {
        let Ok(doc) = xml::parse(data) else { return 0 };
        let mut added = 0;
        let mut rows = Vec::new();
        collect(&doc, "row", &mut rows);
        for row in rows {
            // SpreadsheetML: a cell may jump ahead with ss:Index (1-based).
            let mut cells: Vec<(usize, &xml::Element)> = Vec::new();
            let mut col = 0;
            for c in row.children.iter().filter(|c| c.name.eq_ignore_ascii_case("cell")) {
                col = c.attr("ss:Index").and_then(|v| v.trim().parse().ok()).unwrap_or(col + 1);
                cells.push((col, c));
            }
            let get = |n: usize| cells.iter().find(|(i, _)| *i == n).map(|(_, c)| cell_text(c));
            if let (Some(k), Some(v)) = (get(key_col), get(value_col)) {
                let k = k.trim().to_uppercase();
                if k.starts_with('#') {
                    self.entries.insert(k, v);
                    added += 1;
                }
            }
        }
        added
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Text for a key such as `#uiProfile` (case-insensitive; the `#` is
    /// optional).
    pub fn get(&self, key: &str) -> Option<&str> {
        let k = key.trim();
        let k = if k.starts_with('#') { k.to_uppercase() } else { format!("#{}", k.to_uppercase()) };
        self.entries.get(&k).map(String::as_str)
    }

    /// Resolve interface text: `#KEY` is looked up, anything else is shown
    /// as written. A missing key shows the key itself, as the game does when
    /// a string is absent.
    pub fn resolve<'a>(&'a self, text: &'a str) -> &'a str {
        if text.starts_with('#') {
            self.get(text).unwrap_or(text)
        } else {
            text
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.entries.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }
}

fn collect<'a>(e: &'a xml::Element, name: &str, out: &mut Vec<&'a xml::Element>) {
    for c in &e.children {
        if c.name.eq_ignore_ascii_case(name) {
            out.push(c);
        } else {
            collect(c, name, out);
        }
    }
}

fn cell_text(c: &xml::Element) -> String {
    let mut s = c.text.clone();
    for d in &c.children {
        s.push_str(&cell_text(d));
    }
    s
}

fn decode(raw: &[u8], codepage: u32) -> String {
    match codepage {
        1251 => raw.iter().map(|&b| xml::cp1251_char(b)).collect(),
        65001 => String::from_utf8_lossy(raw).into_owned(),
        _ => raw.iter().map(|&b| xml::cp1252_char(b)).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a tiny image with one row and check the round trip.
    #[test]
    fn reads_rows() {
        let mut img = vec![0u8; LOCDATA_IMAGE_SIZE];
        img[0..4].copy_from_slice(&1252u32.to_le_bytes());
        img[4..8].copy_from_slice(&1u32.to_le_bytes());
        // row 0: key id 0 (bucket 0 item 0), value id 1 (bucket 1 item 0)
        img[8..12].copy_from_slice(&0u32.to_le_bytes());
        img[16..20].copy_from_slice(&1u32.to_le_bytes());
        let s = STRINGS_AT;
        img[s..s + 4].copy_from_slice(&2u32.to_le_bytes());
        let pool = 4 + 2 * BUCKET;
        let put = |img: &mut Vec<u8>, b: usize, off: usize, len: usize, row: u32| {
            let at = s + 4 + b * BUCKET;
            img[at..at + 4].copy_from_slice(&1u32.to_le_bytes());
            img[at + 4..at + 8].copy_from_slice(&(off as u32).to_le_bytes());
            img[at + 8..at + 12].copy_from_slice(&(len as u32).to_le_bytes());
            img[at + 12..at + 16].copy_from_slice(&row.to_le_bytes());
        };
        put(&mut img, 0, pool, 4, 0);
        put(&mut img, 1, pool + 5, 3, u32::MAX);
        img[s + pool..s + pool + 9].copy_from_slice(b"#KEY\0Hi\xe9\0");
        let mut file = b"mdmp".to_vec();
        file.extend_from_slice(&VERSION.to_le_bytes());
        file.extend_from_slice(&img);
        let loc = Localization::from_locdata(&file).unwrap();
        assert_eq!(loc.get("#key"), Some("Hié"));
        assert_eq!(loc.resolve("#Key"), "Hié");
        assert_eq!(loc.resolve("#none"), "#none");
        assert_eq!(loc.resolve("plain"), "plain");
    }
}
