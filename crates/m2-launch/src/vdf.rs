//! Valve KeyValues ("VDF") text, as Steam writes `libraryfolders.vdf` and
//! `appmanifest_<id>.acf`.
//!
//! The grammar is a sequence of `key value` pairs where a value is a string or a
//! `{ ... }` block. Strings are quoted (`"..."` with `\\ \" \n \t` escapes) or bare
//! tokens. `//` starts a comment, and `[$WIN32]`-style conditions are skipped. Keys are
//! case-insensitive.
//!
//! The parser is lenient, because Steam may be rewriting a file while we read it: a
//! block left open at the end is closed, a stray `}` and a key without a value are
//! dropped. It only fails on nesting deeper than [`MAX_DEPTH`].

/// Deepest nesting accepted (Steam's files use 3 or 4 levels).
pub const MAX_DEPTH: usize = 64;

/// A value: a string or a block of key/value pairs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Str(String),
    Obj(Obj),
}

/// A block of key/value pairs, in file order. Keys may repeat.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Obj {
    pub entries: Vec<(String, Value)>,
}

impl Obj {
    /// The first value under `key` (ignoring ASCII case).
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.entries.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v)
    }

    /// The first string value under `key`.
    pub fn str(&self, key: &str) -> Option<&str> {
        self.entries.iter().find_map(|(k, v)| match v {
            Value::Str(s) if k.eq_ignore_ascii_case(key) => Some(s.as_str()),
            _ => None,
        })
    }

    /// The first block under `key`.
    pub fn obj(&self, key: &str) -> Option<&Obj> {
        self.entries.iter().find_map(|(k, v)| match v {
            Value::Obj(o) if k.eq_ignore_ascii_case(key) => Some(o),
            _ => None,
        })
    }

    /// The first block, whatever its key.
    pub fn first_obj(&self) -> Option<&Obj> {
        self.entries.iter().find_map(|(_, v)| match v {
            Value::Obj(o) => Some(o),
            _ => None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VdfError {
    pub line: usize,
    pub message: String,
}

impl std::fmt::Display for VdfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for VdfError {}

enum Tok {
    Str(String),
    Open,
    Close,
}

struct Lexer<'a> {
    s: &'a [u8],
    i: usize,
    line: usize,
}

impl Lexer<'_> {
    fn next(&mut self) -> Option<Tok> {
        loop {
            let c = *self.s.get(self.i)?;
            match c {
                b'\n' => {
                    self.line += 1;
                    self.i += 1;
                }
                c if c.is_ascii_whitespace() => self.i += 1,
                b'/' if self.s.get(self.i + 1) == Some(&b'/') => {
                    while self.i < self.s.len() && self.s[self.i] != b'\n' {
                        self.i += 1;
                    }
                }
                b'{' => {
                    self.i += 1;
                    return Some(Tok::Open);
                }
                b'}' => {
                    self.i += 1;
                    return Some(Tok::Close);
                }
                b'[' => {
                    // A condition such as [$WIN32] or [!$X360]: skip it.
                    while self.i < self.s.len() && self.s[self.i] != b']' && self.s[self.i] != b'\n' {
                        self.i += 1;
                    }
                    self.i += 1;
                }
                b'"' => return Some(Tok::Str(self.quoted())),
                _ => return Some(Tok::Str(self.bare())),
            }
        }
    }

    fn quoted(&mut self) -> String {
        self.i += 1;
        let mut out = Vec::new();
        while let Some(&c) = self.s.get(self.i) {
            self.i += 1;
            match c {
                b'"' => break,
                b'\\' => match self.s.get(self.i) {
                    Some(b'\\') => {
                        out.push(b'\\');
                        self.i += 1;
                    }
                    Some(b'"') => {
                        out.push(b'"');
                        self.i += 1;
                    }
                    Some(b'n') => {
                        out.push(b'\n');
                        self.i += 1;
                    }
                    Some(b't') => {
                        out.push(b'\t');
                        self.i += 1;
                    }
                    // Any other backslash is literal (hand-written `C:\Games`).
                    _ => out.push(b'\\'),
                },
                b'\n' => {
                    self.line += 1;
                    out.push(c);
                }
                _ => out.push(c),
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    fn bare(&mut self) -> String {
        let start = self.i;
        while let Some(&c) = self.s.get(self.i) {
            if c.is_ascii_whitespace() || c == b'{' || c == b'}' || c == b'"' {
                break;
            }
            self.i += 1;
        }
        String::from_utf8_lossy(&self.s[start..self.i]).into_owned()
    }
}

/// Parse KeyValues text. The result holds the top-level pairs (normally one block such
/// as `"libraryfolders" { ... }`).
pub fn parse(text: &str) -> Result<Obj, VdfError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lx = Lexer { s: text.as_bytes(), i: 0, line: 1 };
    let mut stack: Vec<(Obj, String)> = Vec::new();
    let mut cur = Obj::default();
    let mut key: Option<String> = None;
    while let Some(tok) = lx.next() {
        match tok {
            Tok::Str(s) => match key.take() {
                None => key = Some(s),
                Some(k) => cur.entries.push((k, Value::Str(s))),
            },
            Tok::Open => {
                if stack.len() >= MAX_DEPTH {
                    return Err(VdfError { line: lx.line, message: format!("nested deeper than {MAX_DEPTH} levels") });
                }
                let k = key.take().unwrap_or_default();
                stack.push((std::mem::take(&mut cur), k));
            }
            Tok::Close => {
                key = None;
                if let Some((mut parent, k)) = stack.pop() {
                    parent.entries.push((k, Value::Obj(std::mem::take(&mut cur))));
                    cur = parent;
                }
            }
        }
    }
    while let Some((mut parent, k)) = stack.pop() {
        parent.entries.push((k, Value::Obj(std::mem::take(&mut cur))));
        cur = parent;
    }
    Ok(cur)
}

/// The library folder paths in a `libraryfolders.vdf`, in file order. Handles the old
/// format (`"1" "E:\\Steam"`) and the current one (`"0" { "path" "..." }`).
pub fn library_folders(text: &str) -> Vec<String> {
    let Ok(root) = parse(text) else { return Vec::new() };
    let Some(lf) = root.obj("libraryfolders").or_else(|| root.first_obj()) else { return Vec::new() };
    let mut out = Vec::new();
    for (k, v) in &lf.entries {
        if k.is_empty() || !k.bytes().all(|b| b.is_ascii_digit()) {
            continue; // TimeNextStatsReport, ContentStatsID, ...
        }
        let path = match v {
            Value::Str(s) => Some(s.as_str()),
            Value::Obj(o) => o.str("path"),
        };
        if let Some(p) = path.map(str::trim).filter(|p| !p.is_empty()) {
            out.push(p.to_string());
        }
    }
    out
}

/// `AppState.installdir` of an `appmanifest_<id>.acf`: the game's folder name under
/// `steamapps/common`.
pub fn app_install_dir(text: &str) -> Option<String> {
    let root = parse(text).ok()?;
    let app = root.obj("AppState").or_else(|| root.first_obj())?;
    app.str("installdir").map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEW: &str = r#""libraryfolders"
{
	"0"
	{
		"path"		"C:\\Program Files (x86)\\Steam"
		"label"		""
		"contentid"		"123"
		"totalsize"		"0"
		"apps"
		{
			"228980"		"123"
		}
	}
	"1"
	{
		"path"		"E:\\Steam"
		"apps"
		{
			"73020"		"2300000000"
		}
	}
}
"#;

    const OLD: &str = "\"LibraryFolders\"\n{\n\t\"TimeNextStatsReport\"\t\t\"1600000000\"\n\t\"ContentStatsID\"\t\t\"-123\"\n\t\"1\"\t\t\"E:\\\\Steam\"\n\t\"2\"\t\t\"/mnt/games/steam\"\n}\n";

    #[test]
    fn library_formats() {
        assert_eq!(library_folders(NEW), [r"C:\Program Files (x86)\Steam", r"E:\Steam"]);
        assert_eq!(library_folders(OLD), [r"E:\Steam", "/mnt/games/steam"]);
    }

    #[test]
    fn app_manifest() {
        let acf = "\"AppState\"\n{\n\t\"appid\"\t\t\"73020\"\n\t\"name\"\t\t\"Majesty 2 Collection\"\n\t\"installdir\"\t\t\"Majesty 2 Collection\"\n\t\"InstalledDepots\"\n\t{\n\t\t\"73021\"\n\t\t{\n\t\t\t\"manifest\"\t\t\"1\"\n\t\t}\n\t}\n}\n";
        assert_eq!(app_install_dir(acf).as_deref(), Some("Majesty 2 Collection"));
        assert_eq!(app_install_dir("\"AppState\" { \"appid\" \"1\" }"), None);
    }

    #[test]
    fn escapes_comments_bare_tokens_and_conditions() {
        let t = "// header\n\"a\" \"x\\\"y\\\\z\\n\\tq\" // trailing\nbare value\n\"cond\" \"1\" [$WIN32]\n\"k\" { inner \"v\" }\n";
        let o = parse(t).unwrap();
        assert_eq!(o.str("a"), Some("x\"y\\z\n\tq"));
        assert_eq!(o.str("bare"), Some("value"));
        assert_eq!(o.str("COND"), Some("1"));
        assert_eq!(o.obj("k").and_then(|k| k.str("inner")), Some("v"));
        // An unknown escape keeps its backslash.
        assert_eq!(parse(r#""p" "C:\Games\Steam""#).unwrap().str("p"), Some(r"C:\Games\Steam"));
    }

    #[test]
    fn lenient_on_truncated_and_stray_input() {
        // Cut off in the middle of the second library: the first survives.
        let cut = &NEW[..NEW.find("\"E:").unwrap()];
        assert_eq!(library_folders(cut), [r"C:\Program Files (x86)\Steam"]);
        let o = parse("} \"a\" \"1\" } \"b\" { \"c\" ").unwrap();
        assert_eq!(o.str("a"), Some("1"));
        assert!(o.obj("b").is_some());
        // Unterminated string runs to the end.
        assert_eq!(parse("\"a\" \"open").unwrap().str("a"), Some("open"));
        assert!(library_folders("").is_empty());
        assert!(library_folders("garbage {{{ ]]] \"\\").is_empty());
        assert!(library_folders("\u{feff}\"libraryfolders\" { \"0\" { \"path\" \"/x\" } }").contains(&"/x".to_string()));
    }

    #[test]
    fn depth_is_bounded() {
        let deep = "\"a\" {".repeat(MAX_DEPTH + 1);
        assert!(parse(&deep).is_err());
        let ok = "\"a\" {".repeat(MAX_DEPTH);
        assert!(parse(&ok).is_ok());
        // Huge flat input is fine and linear.
        let many = "\"k\" \"v\"\n".repeat(200_000);
        assert_eq!(parse(&many).unwrap().entries.len(), 200_000);
    }

    #[test]
    fn non_ascii_paths() {
        let t = "\"libraryfolders\" { \"0\" { \"path\" \"E:\\\\Spiele\\\\Bibliothèque\" } }";
        assert_eq!(library_folders(t), [r"E:\Spiele\Bibliothèque"]);
    }
}
