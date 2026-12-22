//! A small, forgiving XML reader for the enGUIne files.
//!
//! The interface data is hand-edited XML from a Windows tool chain: files
//! declare `windows-1251` or `UTF-8`, some have no `version` in the
//! declaration, a few carry Russian comments, and a handful of hand edits
//! leave stray text. The reader keeps going where a strict parser would stop:
//! unknown entities stay as written, a mismatched end tag closes the nearest
//! open element of that name (or is ignored), and unclosed elements close at
//! the end of the file.

use std::fmt;

/// One element: its name, attributes, the text directly inside it and its
/// child elements in file order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Element {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub text: String,
    pub children: Vec<Element>,
}

impl Element {
    /// First child with this name (ASCII case-insensitive, as the game
    /// upper-cases names before it looks them up).
    pub fn child(&self, name: &str) -> Option<&Element> {
        self.children.iter().find(|c| c.name.eq_ignore_ascii_case(name))
    }

    /// All children with this name.
    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
        self.children.iter().filter(move |c| c.name.eq_ignore_ascii_case(name))
    }

    /// Trimmed text of the first child with this name.
    pub fn text_of(&self, name: &str) -> Option<&str> {
        self.child(name).map(|c| c.text.trim())
    }

    /// Attribute value (case-insensitive name).
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

/// Why a document could not be read at all.
#[derive(Debug, Clone, PartialEq)]
pub struct XmlError(pub String);

impl fmt::Display for XmlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for XmlError {}

/// Decode file bytes to text. A UTF-8 byte order mark or an `encoding`
/// of UTF-8 means UTF-8; `windows-1252` means code page 1252; anything else
/// (the usual `windows-1251`, or no declaration) is read as UTF-8 when it is
/// valid UTF-8 and as code page 1251 otherwise.
pub fn decode(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    let head = &bytes[..bytes.len().min(200)];
    let head_low: Vec<u8> = head.iter().map(u8::to_ascii_lowercase).collect();
    let declared = |name: &[u8]| head_low.windows(name.len()).any(|w| w == name);
    if declared(b"utf-8") {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    if declared(b"1252") {
        return bytes.iter().map(|&b| cp1252_char(b)).collect();
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_owned(),
        Err(_) => bytes.iter().map(|&b| cp1251_char(b)).collect(),
    }
}

/// Parse a whole document and return its root element. Binary TXML
/// (`txml binv2.0`, which some expansion paks ship in place of the text
/// form) is read with `m2-txml` and turned into the same element shape:
/// each typed value becomes a child named with its type prefix.
pub fn parse(bytes: &[u8]) -> Result<Element, XmlError> {
    if m2_txml::is_binary(bytes) {
        return m2_txml::parse(bytes).map(|n| from_txml(&n)).map_err(|e| XmlError(e.to_string()));
    }
    let text = decode(bytes);
    let mut roots = parse_fragment(&text);
    let pos = roots.iter().position(|e| !e.name.is_empty()).ok_or_else(|| XmlError("no root element".into()))?;
    Ok(roots.swap_remove(pos))
}

/// Parse text that may hold several top-level elements and loose text (the
/// tagged text of localized strings). Loose text becomes elements with an
/// empty name.
pub fn parse_fragment(text: &str) -> Vec<Element> {
    let mut stack: Vec<Element> = vec![Element::default()];
    let b = text.as_bytes();
    let mut i = 0;
    let mut text_start = 0;
    let flush = |stack: &mut Vec<Element>, from: usize, to: usize| {
        if from < to {
            let t = unescape(&text[from..to]);
            let at_root = stack.len() == 1;
            let top = stack.last_mut().unwrap();
            if at_root {
                if !t.trim().is_empty() {
                    top.children.push(Element { text: t, ..Default::default() });
                }
            } else {
                top.text.push_str(&t);
            }
        }
    };
    while i < b.len() {
        if b[i] != b'<' {
            i += 1;
            continue;
        }
        let rest = &text[i..];
        if rest.starts_with("<!--") {
            flush(&mut stack, text_start, i);
            i = find(text, i + 4, "-->").map_or(b.len(), |e| e + 3);
            text_start = i;
        } else if rest.starts_with("<![CDATA[") {
            flush(&mut stack, text_start, i);
            let end = find(text, i + 9, "]]>").unwrap_or(b.len());
            let t = &text[i + 9..end];
            let at_root = stack.len() == 1;
            let top = stack.last_mut().unwrap();
            if at_root {
                top.children.push(Element { text: t.to_owned(), ..Default::default() });
            } else {
                top.text.push_str(t);
            }
            i = (end + 3).min(b.len());
            text_start = i;
        } else if rest.starts_with("<?") || rest.starts_with("<!") {
            flush(&mut stack, text_start, i);
            i = find(text, i + 2, ">").map_or(b.len(), |e| e + 1);
            text_start = i;
        } else if rest.starts_with("</") {
            flush(&mut stack, text_start, i);
            let end = find(text, i + 2, ">").unwrap_or(b.len());
            let name = text[i + 2..end].trim();
            if let Some(depth) = stack.iter().rposition(|e| e.name.eq_ignore_ascii_case(name)) {
                if depth > 0 {
                    while stack.len() > depth {
                        let done = stack.pop().unwrap();
                        stack.last_mut().unwrap().children.push(done);
                    }
                }
            }
            i = (end + 1).min(b.len());
            text_start = i;
        } else if b.get(i + 1).is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_') {
            flush(&mut stack, text_start, i);
            let (el, self_closing, next) = start_tag(text, i + 1);
            if self_closing {
                stack.last_mut().unwrap().children.push(el);
            } else {
                stack.push(el);
            }
            i = next;
            text_start = i;
        } else {
            i += 1; // a lone '<' in text
        }
    }
    flush(&mut stack, text_start, b.len());
    while stack.len() > 1 {
        let done = stack.pop().unwrap();
        stack.last_mut().unwrap().children.push(done);
    }
    stack.pop().unwrap().children
}

fn from_txml(n: &m2_txml::Node) -> Element {
    use m2_txml::Value as V;
    let mut e = Element { name: n.name.clone(), attrs: n.attributes.clone(), ..Default::default() };
    for (k, v) in &n.values {
        let (prefix, text) = match v {
            V::Int(i) => ("i", i.to_string()),
            V::Float(f) => ("f", f.to_string()),
            V::Str(s) => ("s", s.clone()),
            V::Bool(b) => ("b", b.to_string()),
            V::U32(u) => ("s", format!("0x{u:08X}")),
            _ => continue,
        };
        e.children.push(Element { name: format!("{prefix}_{k}"), text, ..Default::default() });
    }
    e.children.extend(n.children.iter().map(from_txml));
    e
}

fn find(text: &str, from: usize, pat: &str) -> Option<usize> {
    text.get(from..)?.find(pat).map(|p| p + from)
}

/// Read a start tag beginning after its `<`. Returns the element, whether it
/// closed itself and the index after the tag.
fn start_tag(text: &str, from: usize) -> (Element, bool, usize) {
    let b = text.as_bytes();
    let mut i = from;
    while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' && b[i] != b'/' {
        i += 1;
    }
    let mut el = Element { name: text[from..i].to_owned(), ..Default::default() };
    loop {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() {
            return (el, false, i);
        }
        match b[i] {
            b'>' => return (el, false, i + 1),
            b'/' => {
                let end = find(text, i, ">").unwrap_or(b.len());
                return (el, true, (end + 1).min(b.len()));
            }
            _ => {}
        }
        let ks = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && !matches!(b[i], b'=' | b'>' | b'/') {
            i += 1;
        }
        let key = text[ks..i].to_owned();
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if i < b.len() && b[i] == b'=' {
            i += 1;
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < b.len() && (b[i] == b'"' || b[i] == b'\'') {
                let q = b[i] as char;
                let end = text[i + 1..].find(q).map_or(b.len(), |p| p + i + 1);
                value = unescape(&text[i + 1..end]);
                i = (end + 1).min(b.len());
            } else {
                let vs = i;
                while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' {
                    i += 1;
                }
                value = unescape(&text[vs..i]);
            }
        }
        if key.is_empty() {
            i += 1;
        } else {
            el.attrs.push((key, value));
        }
    }
}

/// Replace the five named entities and numeric character references.
/// Anything else is kept as written.
pub fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        rest = &rest[p..];
        let end = rest.find(';').filter(|&e| e <= 10);
        let rep = end.and_then(|e| {
            let ent = &rest[1..e];
            let c = match ent {
                "lt" => Some('<'),
                "gt" => Some('>'),
                "amp" => Some('&'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ if ent.starts_with("#x") || ent.starts_with("#X") => u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32),
                _ if ent.starts_with('#') => ent[1..].parse().ok().and_then(char::from_u32),
                _ => None,
            };
            c.map(|c| (c, e))
        });
        match rep {
            Some((c, e)) => {
                out.push(c);
                rest = &rest[e + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

const CP1252_HI: [u16; 32] = [
    0x20AC, 0x0081, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0x008D, 0x017D, 0x008F,
    0x0090, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x009D, 0x017E, 0x0178,
];

const CP1251_HI: [u16; 64] = [
    0x0402, 0x0403, 0x201A, 0x0453, 0x201E, 0x2026, 0x2020, 0x2021, 0x20AC, 0x2030, 0x0409, 0x2039, 0x040A, 0x040C, 0x040B, 0x040F,
    0x0452, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x0098, 0x2122, 0x0459, 0x203A, 0x045A, 0x045C, 0x045B, 0x045F,
    0x00A0, 0x040E, 0x045E, 0x0408, 0x00A4, 0x0490, 0x00A6, 0x00A7, 0x0401, 0x00A9, 0x0404, 0x00AB, 0x00AC, 0x00AD, 0x00AE, 0x0407,
    0x00B0, 0x00B1, 0x0406, 0x0456, 0x0491, 0x00B5, 0x00B6, 0x00B7, 0x0451, 0x2116, 0x0454, 0x00BB, 0x0458, 0x0405, 0x0455, 0x0457,
];

/// Code page 1252 byte to Unicode.
pub fn cp1252_char(b: u8) -> char {
    match b {
        0x80..=0x9F => char::from_u32(CP1252_HI[(b - 0x80) as usize] as u32).unwrap_or('?'),
        _ => b as char,
    }
}

/// Unicode to code page 1252 byte, if the character exists there.
pub fn cp1252_byte(c: char) -> Option<u8> {
    let u = c as u32;
    match u {
        0..=0x7F | 0xA0..=0xFF => Some(u as u8),
        _ => CP1252_HI.iter().position(|&h| h as u32 == u).map(|p| 0x80 + p as u8),
    }
}

/// Code page 1251 byte to Unicode.
pub fn cp1251_char(b: u8) -> char {
    match b {
        0..=0x7F => b as char,
        0x80..=0xBF => char::from_u32(CP1251_HI[(b - 0x80) as usize] as u32).unwrap_or('?'),
        _ => char::from_u32(0x0410 + (b - 0xC0) as u32).unwrap_or('?'),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tolerantly() {
        let doc = parse(b"<?xml encoding=\"Windows-1251\"?>\r\n<!-- c --><A x='1' y = \"a&amp;b\"><b>t&lt;</b><c/><d>1</e></d>tail</A>").unwrap();
        assert_eq!(doc.name, "A");
        assert_eq!(doc.attr("y"), Some("a&b"));
        assert_eq!(doc.text_of("B"), Some("t<"));
        assert!(doc.child("c").is_some());
        assert_eq!(doc.text_of("d"), Some("1"));
        assert_eq!(doc.text.trim(), "tail");
    }

    #[test]
    fn fragments_keep_loose_text() {
        let f = parse_fragment("<font face=\"x\">Gold:</font> 12");
        assert_eq!(f.len(), 2);
        assert_eq!(f[0].name, "font");
        assert_eq!(f[0].text, "Gold:");
        assert_eq!(f[1].text, " 12");
    }

    #[test]
    fn code_pages() {
        assert_eq!(cp1251_char(0xC0), 'А');
        assert_eq!(cp1251_char(0xFF), 'я');
        assert_eq!(cp1252_char(0x80), '€');
        assert_eq!(cp1252_byte('€'), Some(0x80));
        assert_eq!(cp1252_byte('é'), Some(0xE9));
    }
}
