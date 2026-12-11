//! XML elements as Soar's ElementXML writes and reads them (Core/ElementXML): the XML trace the
//! Java debugger draws its trace window from, and the SML messages of the wire protocol.
//!
//! Soar keeps an element's attributes in a map ordered by name (`strcmp`), writes every element
//! with an end tag (`<a></a>`), and escapes `< > & " '` in attribute values and character data.

use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct XEl {
    pub tag: String,
    pub attrs: BTreeMap<String, String>,
    pub kids: Vec<XEl>,
    pub text: Option<String>,
}

pub fn escape(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
}

impl XEl {
    pub fn new(tag: &str) -> XEl {
        XEl { tag: tag.to_string(), ..Default::default() }
    }

    pub fn att(mut self, k: &str, v: &str) -> XEl {
        self.attrs.insert(k.to_string(), v.to_string());
        self
    }

    pub fn kid(mut self, k: XEl) -> XEl {
        self.kids.push(k);
        self
    }

    pub fn with_text(mut self, t: &str) -> XEl {
        self.text = Some(t.to_string());
        self
    }

    pub fn get(&self, k: &str) -> Option<&str> {
        self.attrs.get(k).map(|s| s.as_str())
    }

    pub fn child(&self, tag: &str) -> Option<&XEl> {
        self.kids.iter().find(|k| k.tag == tag)
    }

    /// `GenerateXMLString`.
    pub fn write(&self, out: &mut String) {
        out.push('<');
        out.push_str(&self.tag);
        for (k, v) in &self.attrs {
            out.push(' ');
            out.push_str(k);
            out.push_str("=\"");
            escape(v, out);
            out.push('"');
        }
        out.push('>');
        if let Some(t) = &self.text {
            escape(t, out);
        }
        for k in &self.kids {
            k.write(out);
        }
        out.push_str("</");
        out.push_str(&self.tag);
        out.push('>');
    }

    pub fn to_xml(&self) -> String {
        let mut s = String::new();
        self.write(&mut s);
        s
    }
}

/// `XMLTrace`: elements built tag by tag under a `<trace>` root.
#[derive(Clone, Debug)]
pub struct XmlTrace {
    stack: Vec<XEl>,
    /// Nothing is listening: the trace is not built.
    pub off: bool,
}

impl Default for XmlTrace {
    fn default() -> Self {
        XmlTrace { stack: vec![XEl::new("trace")], off: false }
    }
}

impl XmlTrace {
    pub fn begin(&mut self, tag: &str) {
        if self.off {
            return;
        }
        self.stack.push(XEl::new(tag));
    }

    pub fn att(&mut self, k: &str, v: &str) {
        if self.off {
            return;
        }
        if let Some(e) = self.stack.last_mut() {
            e.attrs.insert(k.to_string(), v.to_string());
        }
    }

    pub fn end(&mut self) {
        if !self.off && self.stack.len() > 1 {
            let e = self.stack.pop().unwrap();
            self.stack.last_mut().unwrap().kids.push(e);
        }
    }

    pub fn object(&mut self, tag: &str, k: &str, v: &str) {
        self.begin(tag);
        self.att(k, v);
        self.end();
    }

    pub fn is_empty(&self) -> bool {
        self.stack.len() == 1 && self.stack[0].kids.is_empty()
    }

    /// `DetatchObject` and `Reset`: the trace so far, closing any tags left open.
    pub fn take(&mut self) -> XEl {
        while self.stack.len() > 1 {
            self.end();
        }
        std::mem::replace(&mut self.stack[0], XEl::new("trace"))
    }
}

/// Parse one XML document (`ParseXMLString`): elements, attributes, character data (with the
/// five entities and numeric references), CDATA sections; comments and declarations skipped.
pub fn parse(s: &str) -> Result<XEl, String> {
    let b = s.as_bytes();
    let mut i = 0;
    let e = parse_el(s, b, &mut i)?;
    Ok(e)
}

fn skip_ws(b: &[u8], i: &mut usize) {
    while *i < b.len() && (b[*i] as char).is_ascii_whitespace() {
        *i += 1;
    }
}

fn skip_misc(s: &str, b: &[u8], i: &mut usize) {
    loop {
        skip_ws(b, i);
        if s[*i..].starts_with("<?") {
            *i = s[*i..].find("?>").map(|k| *i + k + 2).unwrap_or(b.len());
        } else if s[*i..].starts_with("<!--") {
            *i = s[*i..].find("-->").map(|k| *i + k + 3).unwrap_or(b.len());
        } else if s[*i..].starts_with("<!DOCTYPE") {
            *i = s[*i..].find('>').map(|k| *i + k + 1).unwrap_or(b.len());
        } else {
            break;
        }
    }
}

fn unescape(t: &str) -> String {
    if !t.contains('&') {
        return t.to_string();
    }
    let mut o = String::new();
    let mut rest = t;
    while let Some(p) = rest.find('&') {
        o.push_str(&rest[..p]);
        rest = &rest[p..];
        let end = rest.find(';').unwrap_or(0);
        let ent = &rest[1..end.max(1)];
        let rep = match ent {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ if ent.starts_with("#x") => u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32),
            _ if ent.starts_with('#') => ent[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match rep {
            Some(c) if end > 0 => {
                o.push(c);
                rest = &rest[end + 1..];
            }
            _ => {
                o.push('&');
                rest = &rest[1..];
            }
        }
    }
    o.push_str(rest);
    o
}

fn parse_el(s: &str, b: &[u8], i: &mut usize) -> Result<XEl, String> {
    skip_misc(s, b, i);
    if *i >= b.len() || b[*i] != b'<' {
        return Err("expected '<'".into());
    }
    *i += 1;
    let st = *i;
    while *i < b.len() && !(b[*i] as char).is_ascii_whitespace() && b[*i] != b'>' && b[*i] != b'/' {
        *i += 1;
    }
    let mut e = XEl::new(&s[st..*i]);
    loop {
        skip_ws(b, i);
        if *i >= b.len() {
            return Err("unexpected end in tag".into());
        }
        if b[*i] == b'/' {
            *i += 1;
            if *i < b.len() && b[*i] == b'>' {
                *i += 1;
                return Ok(e);
            }
            return Err("bad '/'".into());
        }
        if b[*i] == b'>' {
            *i += 1;
            break;
        }
        let ks = *i;
        while *i < b.len() && b[*i] != b'=' && !(b[*i] as char).is_ascii_whitespace() {
            *i += 1;
        }
        let k = s[ks..*i].to_string();
        skip_ws(b, i);
        if *i >= b.len() || b[*i] != b'=' {
            return Err("expected '='".into());
        }
        *i += 1;
        skip_ws(b, i);
        let q = b[*i];
        if q != b'"' && q != b'\'' {
            return Err("expected quote".into());
        }
        *i += 1;
        let vs = *i;
        while *i < b.len() && b[*i] != q {
            *i += 1;
        }
        let v = unescape(&s[vs..*i]);
        *i += 1;
        e.attrs.insert(k, v);
    }
    // contents
    let mut text = String::new();
    let mut has_text = false;
    loop {
        if *i >= b.len() {
            return Err("unexpected end in content".into());
        }
        if s[*i..].starts_with("</") {
            *i = s[*i..].find('>').map(|k| *i + k + 1).ok_or("bad end tag")?;
            break;
        } else if s[*i..].starts_with("<![CDATA[") {
            let st = *i + 9;
            let en = s[st..].find("]]>").map(|k| st + k).ok_or("bad CDATA")?;
            text.push_str(&s[st..en]);
            has_text = true;
            *i = en + 3;
        } else if s[*i..].starts_with("<!--") {
            *i = s[*i..].find("-->").map(|k| *i + k + 3).ok_or("bad comment")?;
        } else if b[*i] == b'<' {
            let k = parse_el(s, b, i)?;
            e.kids.push(k);
        } else {
            let st = *i;
            while *i < b.len() && b[*i] != b'<' {
                *i += 1;
            }
            text.push_str(&unescape(&s[st..*i]));
            has_text = true;
        }
    }
    if has_text && (!text.trim().is_empty() || e.kids.is_empty()) {
        e.text = Some(text);
    }
    Ok(e)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip() {
        let s = r#"<sml doctype="call" id="1" smlversion="9.6.50"><command name="cmdline"><arg param="line">print &lt;s&gt; &apos;x&apos;</arg></command></sml>"#;
        let e = parse(s).unwrap();
        assert_eq!(e.to_xml(), s);
        assert_eq!(e.child("command").unwrap().kids[0].text.as_deref(), Some("print <s> 'x'"));
    }
}
