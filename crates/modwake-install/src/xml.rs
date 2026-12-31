//! A small, non-validating XML reader. Enough for FOMOD `ModuleConfig.xml`
//! files: elements, attributes, text, comments, CDATA and declarations.
//! DTDs and external entities are skipped, never resolved.

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Element {
    pub name: String,
    pub attributes: Vec<(String, String)>,
    pub children: Vec<Element>,
    pub text: String,
}

impl Element {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    pub fn child(&self, name: &str) -> Option<&Element> {
        self.children
            .iter()
            .find(|child| child.name.eq_ignore_ascii_case(name))
    }

    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
        self.children
            .iter()
            .filter(move |child| child.name.eq_ignore_ascii_case(name))
    }

    pub fn trimmed_text(&self) -> &str {
        self.text.trim()
    }
}

const MAX_DEPTH: usize = 128;

/// Decodes UTF-8 or UTF-16 (with a byte order mark), which FOMOD files use both.
pub fn decode(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(rest, u16::from_le_bytes);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(rest, u16::from_be_bytes);
    }
    let rest = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    // UTF-16 without a BOM still shows as `<\0`.
    if rest.len() >= 2 && rest[0] == b'<' && rest[1] == 0 {
        return utf16(rest, u16::from_le_bytes);
    }
    String::from_utf8_lossy(rest).into_owned()
}

fn utf16(bytes: &[u8], read: fn([u8; 2]) -> u16) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|pair| read([pair[0], pair[1]]))
        .collect();
    String::from_utf16_lossy(&units)
}

/// Parses a document and returns its root element.
pub fn parse(source: &str) -> Result<Element, String> {
    let mut parser = Parser {
        src: source.as_bytes(),
        text: source,
        pos: 0,
    };
    parser.skip_misc()?;
    let root = parser.element(0)?;
    Ok(root)
}

struct Parser<'a> {
    src: &'a [u8],
    text: &'a str,
    pos: usize,
}

impl Parser<'_> {
    fn starts_with(&self, prefix: &str) -> bool {
        self.src[self.pos..].starts_with(prefix.as_bytes())
    }

    fn skip_until(&mut self, end: &str) -> Result<(), String> {
        match self.text[self.pos..].find(end) {
            Some(offset) => {
                self.pos += offset + end.len();
                Ok(())
            }
            None => Err(format!("unterminated construct, expected {end:?}")),
        }
    }

    fn skip_whitespace(&mut self) {
        while self.pos < self.src.len() && self.src[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    /// Skips declarations, comments, processing instructions and the DOCTYPE.
    fn skip_misc(&mut self) -> Result<(), String> {
        loop {
            self.skip_whitespace();
            if self.starts_with("<?") {
                self.skip_until("?>")?;
            } else if self.starts_with("<!--") {
                self.skip_until("-->")?;
            } else if self.starts_with("<!") {
                self.skip_doctype()?;
            } else {
                return Ok(());
            }
        }
    }

    fn skip_doctype(&mut self) -> Result<(), String> {
        let mut depth = 0i32;
        while self.pos < self.src.len() {
            match self.src[self.pos] {
                b'[' => depth += 1,
                b']' => depth -= 1,
                b'>' if depth <= 0 => {
                    self.pos += 1;
                    return Ok(());
                }
                _ => {}
            }
            self.pos += 1;
        }
        Err("unterminated DOCTYPE".into())
    }

    fn name(&mut self) -> Result<String, String> {
        let start = self.pos;
        while self.pos < self.src.len() {
            let byte = self.src[self.pos];
            if byte.is_ascii_whitespace() || matches!(byte, b'>' | b'/' | b'=') {
                break;
            }
            self.pos += 1;
        }
        if start == self.pos {
            return Err(format!("expected a name at byte {start}"));
        }
        let raw = &self.text[start..self.pos];
        // Drop namespace prefixes such as `xs:`.
        Ok(raw.rsplit(':').next().unwrap_or(raw).to_owned())
    }

    fn element(&mut self, depth: usize) -> Result<Element, String> {
        if depth > MAX_DEPTH {
            return Err("the document is nested too deeply".into());
        }
        if !self.starts_with("<") {
            return Err(format!("expected '<' at byte {}", self.pos));
        }
        self.pos += 1;
        let mut element = Element {
            name: self.name()?,
            ..Element::default()
        };

        loop {
            self.skip_whitespace();
            if self.starts_with("/>") {
                self.pos += 2;
                return Ok(element);
            }
            if self.starts_with(">") {
                self.pos += 1;
                break;
            }
            let key = self.name()?;
            self.skip_whitespace();
            if !self.starts_with("=") {
                return Err(format!("attribute {key:?} has no value"));
            }
            self.pos += 1;
            self.skip_whitespace();
            let quote = *self.src.get(self.pos).ok_or("unexpected end of document")?;
            if quote != b'"' && quote != b'\'' {
                return Err(format!("attribute {key:?} is not quoted"));
            }
            self.pos += 1;
            let start = self.pos;
            while self.pos < self.src.len() && self.src[self.pos] != quote {
                self.pos += 1;
            }
            if self.pos >= self.src.len() {
                return Err(format!("attribute {key:?} is not terminated"));
            }
            let value = unescape(&self.text[start..self.pos]);
            self.pos += 1;
            element.attributes.push((key, value));
        }

        loop {
            if self.pos >= self.src.len() {
                return Err(format!("element {:?} is not closed", element.name));
            }
            if self.starts_with("</") {
                self.pos += 2;
                let _ = self.name()?;
                self.skip_whitespace();
                if !self.starts_with(">") {
                    return Err("malformed closing tag".into());
                }
                self.pos += 1;
                return Ok(element);
            }
            if self.starts_with("<!--") {
                self.skip_until("-->")?;
            } else if self.starts_with("<![CDATA[") {
                self.pos += "<![CDATA[".len();
                let start = self.pos;
                self.skip_until("]]>")?;
                element.text.push_str(&self.text[start..self.pos - 3]);
            } else if self.starts_with("<?") {
                self.skip_until("?>")?;
            } else if self.starts_with("<") {
                let child = self.element(depth + 1)?;
                element.children.push(child);
            } else {
                let start = self.pos;
                while self.pos < self.src.len() && self.src[self.pos] != b'<' {
                    self.pos += 1;
                }
                element.text.push_str(&unescape(&self.text[start..self.pos]));
            }
        }
    }
}

fn unescape(raw: &str) -> String {
    if !raw.contains('&') {
        return raw.to_owned();
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(index) = rest.find('&') {
        out.push_str(&rest[..index]);
        rest = &rest[index..];
        let Some(end) = rest.find(';').filter(|end| *end <= 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let entity = &rest[1..end];
        let decoded = match entity {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => entity
                .strip_prefix("#x")
                .or_else(|| entity.strip_prefix("#X"))
                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                .or_else(|| entity.strip_prefix('#').and_then(|dec| dec.parse().ok()))
                .and_then(char::from_u32),
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_elements_attributes_and_text() {
        let doc = r#"<?xml version="1.0" encoding="utf-16"?>
            <!-- header -->
            <config xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
              <moduleName>Cool &amp; Nice</moduleName>
              <file source='a\b.esp' destination="b.esp"/>
              <description><![CDATA[<b>raw</b>]]></description>
            </config>"#;
        let root = parse(doc).unwrap();
        assert_eq!(root.name, "config");
        assert_eq!(root.child("moduleName").unwrap().trimmed_text(), "Cool & Nice");
        let file = root.child("file").unwrap();
        assert_eq!(file.attr("source"), Some("a\\b.esp"));
        assert_eq!(root.child("description").unwrap().trimmed_text(), "<b>raw</b>");
    }

    #[test]
    fn decodes_utf16_with_bom() {
        let text = "<a>hi</a>";
        let mut bytes = vec![0xFF, 0xFE];
        for unit in text.encode_utf16() {
            bytes.extend(unit.to_le_bytes());
        }
        assert_eq!(decode(&bytes), text);
    }

    #[test]
    fn rejects_broken_documents() {
        assert!(parse("<a><b></a>").is_err());
        assert!(parse("<a attr=x/>").is_err());
        assert!(parse("<a>").is_err());
    }
}
