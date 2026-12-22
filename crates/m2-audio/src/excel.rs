//! Just enough of Excel 2003 XML (SpreadsheetML) to read the sound tables
//! (snd_material_playlists.xml, ducking.xml): worksheets of rows of cells,
//! with `ss:Index` skipping to a 1-based column.

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sheet {
    pub name: String,
    /// Rows of cells; empty cells are empty strings.
    pub rows: Vec<Vec<String>>,
}

impl Sheet {
    pub fn cell(&self, row: usize, col: usize) -> &str {
        self.rows.get(row).and_then(|r| r.get(col)).map(|s| s.as_str()).unwrap_or("")
    }
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = tag;
    while let Some(p) = rest.find(name) {
        let after = &rest[p + name.len()..];
        let before_ok = p == 0 || rest.as_bytes()[p - 1].is_ascii_whitespace();
        let a = after.trim_start();
        if before_ok && a.starts_with('=') {
            let a = a[1..].trim_start();
            let q = a.chars().next()?;
            if q == '"' || q == '\'' {
                let end = a[1..].find(q)?;
                return Some(&a[1..1 + end]);
            }
        }
        rest = after;
    }
    None
}

fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_owned();
    }
    let mut out = String::new();
    let mut rest = s;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        let tail = &rest[p..];
        let end = tail.find(';').unwrap_or(0);
        let ent = &tail[1..end.max(1)];
        let rep = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ if ent.starts_with("#x") => u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32),
            _ if ent.starts_with('#') => ent[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match (rep, end) {
            (Some(c), e) if e > 0 => {
                out.push(c);
                rest = &tail[e + 1..];
            }
            _ => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// All worksheets of a SpreadsheetML document. Bytes are read as UTF-8
/// with invalid sequences replaced.
pub fn parse(data: &[u8]) -> Vec<Sheet> {
    let text = String::from_utf8_lossy(data);
    let s = text.as_ref();
    let mut sheets = Vec::new();
    let mut sheet: Option<Sheet> = None;
    let mut row: Option<Vec<String>> = None;
    let mut col = 0usize;
    let mut in_data = false;
    let mut data_text = String::new();
    let mut i = 0;
    while let Some(lt) = s[i..].find('<') {
        let start = i + lt;
        if in_data {
            data_text.push_str(&s[i..start]);
        }
        let Some(gt) = s[start..].find('>') else { break };
        let tag = &s[start + 1..start + gt];
        i = start + gt + 1;
        if tag.starts_with('?') || tag.starts_with('!') {
            continue;
        }
        let closing = tag.starts_with('/');
        let self_closing = tag.ends_with('/');
        let body = tag.trim_start_matches('/').trim_end_matches('/');
        let name = body.split(|c: char| c.is_ascii_whitespace()).next().unwrap_or("");
        let local = name.rsplit(':').next().unwrap_or(name);
        match (local, closing) {
            ("Worksheet", false) => {
                sheet = Some(Sheet { name: attr(body, "ss:Name").unwrap_or("").to_owned(), rows: Vec::new() });
                if self_closing {
                    sheets.extend(sheet.take());
                }
            }
            ("Worksheet", true) => sheets.extend(sheet.take()),
            ("Row", false) => {
                let mut r = Vec::new();
                if let Some(ix) = attr(body, "ss:Index").and_then(|v| v.parse::<usize>().ok()) {
                    if let Some(sh) = sheet.as_mut() {
                        while sh.rows.len() + 1 < ix {
                            sh.rows.push(Vec::new());
                        }
                    }
                }
                col = 0;
                if self_closing {
                    if let Some(sh) = sheet.as_mut() {
                        sh.rows.push(std::mem::take(&mut r));
                    }
                } else {
                    row = Some(r);
                }
            }
            ("Row", true) => {
                if let (Some(sh), Some(r)) = (sheet.as_mut(), row.take()) {
                    sh.rows.push(r);
                }
            }
            ("Cell", false) => {
                if let Some(ix) = attr(body, "ss:Index").and_then(|v| v.parse::<usize>().ok()) {
                    col = ix.saturating_sub(1);
                }
                if let Some(r) = row.as_mut() {
                    while r.len() <= col {
                        r.push(String::new());
                    }
                }
                if self_closing {
                    col += 1;
                }
            }
            ("Cell", true) => col += 1,
            ("Data", false) => {
                if !self_closing {
                    in_data = true;
                    data_text.clear();
                }
            }
            ("Data", true) => {
                in_data = false;
                if let Some(r) = row.as_mut() {
                    while r.len() <= col {
                        r.push(String::new());
                    }
                    r[col] = unescape(data_text.trim());
                }
            }
            _ => {}
        }
    }
    sheets
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_cells_and_index() {
        let x = br#"<?xml version="1.0"?>
<Workbook xmlns:ss="urn:schemas-microsoft-com:office:spreadsheet">
 <Worksheet ss:Name="ducking">
  <Table>
   <Row>
    <Cell ss:Index="2"><Data ss:Type="String">a</Data></Cell>
    <Cell><Data ss:Type="String">b &amp; c</Data></Cell>
   </Row>
   <Row ss:Index="3">
    <Cell><Data ss:Type="String">x</Data></Cell>
    <Cell/>
    <Cell><Data ss:Type="Number">0.5</Data></Cell>
   </Row>
  </Table>
 </Worksheet>
</Workbook>"#;
        let s = parse(x);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].name, "ducking");
        assert_eq!(s[0].rows, vec![vec!["".to_string(), "a".into(), "b & c".into()], vec![], vec!["x".into(), "".into(), "0.5".into()]]);
        assert_eq!(s[0].cell(2, 2), "0.5");
        assert_eq!(s[0].cell(9, 9), "");
    }
}
