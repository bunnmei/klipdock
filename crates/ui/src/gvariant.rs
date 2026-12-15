//! Minimal parser for the GVariant text format printed by `gdbus call`.

#[derive(Debug, Clone, PartialEq)]
pub enum GV {
    Str(String),
    Int(i64),
    Bool(bool),
    Arr(Vec<GV>),
    Tup(Vec<GV>),
}

impl GV {
    pub fn items(&self) -> &[GV] {
        match self {
            GV::Arr(v) | GV::Tup(v) => v,
            _ => &[],
        }
    }
    pub fn get(&self, i: usize) -> Option<&GV> {
        self.items().get(i)
    }
    pub fn str(&self) -> Option<&str> {
        match self {
            GV::Str(s) => Some(s),
            _ => None,
        }
    }
    pub fn int(&self) -> Option<i64> {
        match self {
            GV::Int(n) => Some(*n),
            _ => None,
        }
    }
}

pub fn parse(s: &str) -> Result<GV, String> {
    let mut p = P { c: s.chars().collect(), i: 0 };
    let v = p.value()?;
    p.ws();
    if p.i != p.c.len() {
        return Err(format!("trailing data at {}", p.i));
    }
    Ok(v)
}

struct P {
    c: Vec<char>,
    i: usize,
}

impl P {
    fn peek(&self) -> Option<char> {
        self.c.get(self.i).copied()
    }
    fn ws(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.i += 1;
        }
    }
    fn value(&mut self) -> Result<GV, String> {
        self.ws();
        match self.peek().ok_or("unexpected end")? {
            '@' => {
                // Type annotation such as `@a(ai)`.
                while self.peek().is_some_and(|c| !c.is_whitespace()) {
                    self.i += 1;
                }
                self.value()
            }
            '(' => self.seq(')').map(GV::Tup),
            '[' => self.seq(']').map(GV::Arr),
            '<' => {
                self.i += 1;
                let v = self.value()?;
                self.ws();
                if self.peek() != Some('>') {
                    return Err("expected >".into());
                }
                self.i += 1;
                Ok(v)
            }
            q @ ('\'' | '"') => self.string(q),
            c if c == '-' || c.is_ascii_digit() => self.number(),
            c if c.is_ascii_alphabetic() => {
                let st = self.i;
                while self.peek().is_some_and(|c| c.is_ascii_alphanumeric()) {
                    self.i += 1;
                }
                let w: String = self.c[st..self.i].iter().collect();
                match w.as_str() {
                    "true" => Ok(GV::Bool(true)),
                    "false" => Ok(GV::Bool(false)),
                    // Type keywords: byte, int32, uint32, objectpath, ...
                    _ => self.value(),
                }
            }
            c => Err(format!("unexpected '{c}' at {}", self.i)),
        }
    }
    fn seq(&mut self, close: char) -> Result<Vec<GV>, String> {
        self.i += 1;
        let mut out = Vec::new();
        loop {
            self.ws();
            if self.peek() == Some(close) {
                self.i += 1;
                return Ok(out);
            }
            out.push(self.value()?);
            self.ws();
            match self.peek() {
                Some(',') => self.i += 1,
                Some(c) if c == close => {}
                _ => return Err(format!("expected , or {close} at {}", self.i)),
            }
        }
    }
    fn string(&mut self, q: char) -> Result<GV, String> {
        self.i += 1;
        let mut s = String::new();
        loop {
            let c = self.peek().ok_or("unterminated string")?;
            self.i += 1;
            match c {
                '\\' => {
                    let e = self.peek().ok_or("bad escape")?;
                    self.i += 1;
                    match e {
                        'n' => s.push('\n'),
                        't' => s.push('\t'),
                        'r' => s.push('\r'),
                        'u' | 'U' => {
                            let n = if e == 'u' { 4 } else { 8 };
                            let hex: String = self.c[self.i..(self.i + n).min(self.c.len())].iter().collect();
                            self.i += n;
                            let ch = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32).ok_or("bad \\u")?;
                            s.push(ch);
                        }
                        other => s.push(other),
                    }
                }
                c if c == q => return Ok(GV::Str(s)),
                c => s.push(c),
            }
        }
    }
    fn number(&mut self) -> Result<GV, String> {
        let st = self.i;
        self.i += 1;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.i += 1;
        }
        let w: String = self.c[st..self.i].iter().collect();
        w.parse().map(GV::Int).map_err(|e| format!("{e}: {w}"))
    }
}

/// Quote a string as a GVariant text literal.
pub fn quote(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('\'');
    for c in s.chars() {
        match c {
            '\'' | '\\' => {
                o.push('\\');
                o.push(c);
            }
            '\n' => o.push_str("\\n"),
            c => o.push(c),
        }
    }
    o.push('\'');
    o
}

pub fn str_array(v: &[String]) -> String {
    format!("[{}]", v.iter().map(|s| quote(s)).collect::<Vec<_>>().join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gdbus_output() {
        let s = "([('show-on-mouse-pos', 'クリップボード\\'履歴', 'plasmashell', 'plasmashell', 'default', 'Default Context', [268435542], [268435542])],)";
        let v = parse(s).unwrap();
        let info = v.get(0).unwrap().get(0).unwrap();
        assert_eq!(info.get(0).unwrap().str(), Some("show-on-mouse-pos"));
        assert_eq!(info.get(1).unwrap().str(), Some("クリップボード'履歴"));
        assert_eq!(info.get(6).unwrap().get(0).unwrap().int(), Some(268435542));
        assert_eq!(parse("(@a(ai) [],)").unwrap(), GV::Tup(vec![GV::Arr(vec![])]));
        assert_eq!(parse("(uint32 5, true)").unwrap(), GV::Tup(vec![GV::Int(5), GV::Bool(true)]));
        assert_eq!(parse("()").unwrap(), GV::Tup(vec![]));
    }

    #[test]
    fn quote_roundtrip() {
        let q = quote("a'b\\c");
        assert_eq!(parse(&q).unwrap().str(), Some("a'b\\c"));
    }
}
