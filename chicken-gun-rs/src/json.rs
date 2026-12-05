// Minimal JSON parser (no serde — crates.io unreachable).
#[derive(Debug, Clone)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    pub fn parse(s: &str) -> Result<Json, String> {
        let b = s.as_bytes();
        let mut i = 0usize;
        let v = parse_value(b, &mut i)?;
        skip_ws(b, &mut i);
        Ok(v)
    }

    pub fn get(&self, key: &str) -> Option<&Json> {
        if let Json::Obj(m) = self {
            m.iter().find(|(k, _)| k == key).map(|(_, v)| v)
        } else {
            None
        }
    }
    pub fn idx(&self, i: usize) -> Option<&Json> {
        if let Json::Arr(a) = self {
            a.get(i)
        } else {
            None
        }
    }
    pub fn f(&self, key: &str) -> Option<f64> {
        self.get(key).and_then(|v| v.as_f64())
    }
    pub fn as_f64(&self) -> Option<f64> {
        if let Json::Num(n) = self {
            Some(*n)
        } else {
            None
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        if let Json::Str(s) = self {
            Some(s)
        } else {
            None
        }
    }
    pub fn as_arr(&self) -> Option<&[Json]> {
        if let Json::Arr(a) = self {
            Some(a)
        } else {
            None
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        if let Json::Bool(b) = self {
            Some(*b)
        } else {
            None
        }
    }
}

fn skip_ws(b: &[u8], i: &mut usize) {
    while *i < b.len() && matches!(b[*i], b' ' | b'\t' | b'\n' | b'\r') {
        *i += 1;
    }
}

fn parse_value(b: &[u8], i: &mut usize) -> Result<Json, String> {
    skip_ws(b, i);
    if *i >= b.len() {
        return Err("eof".into());
    }
    match b[*i] {
        b'{' => parse_obj(b, i),
        b'[' => parse_arr(b, i),
        b'"' => Ok(Json::Str(parse_str(b, i)?)),
        b't' => {
            expect(b, i, b"true")?;
            Ok(Json::Bool(true))
        }
        b'f' => {
            expect(b, i, b"false")?;
            Ok(Json::Bool(false))
        }
        b'n' => {
            expect(b, i, b"null")?;
            Ok(Json::Null)
        }
        _ => parse_num(b, i),
    }
}

fn expect(b: &[u8], i: &mut usize, w: &[u8]) -> Result<(), String> {
    if b.len() >= *i + w.len() && &b[*i..*i + w.len()] == w {
        *i += w.len();
        Ok(())
    } else {
        Err(format!("expected {:?} at {}", w, i))
    }
}

fn parse_num(b: &[u8], i: &mut usize) -> Result<Json, String> {
    let s = *i;
    if *i < b.len() && (b[*i] == b'-' || b[*i] == b'+') {
        *i += 1;
    }
    while *i < b.len()
        && (b[*i].is_ascii_digit()
            || b[*i] == b'.'
            || b[*i] == b'e'
            || b[*i] == b'E'
            || b[*i] == b'-'
            || b[*i] == b'+')
    {
        *i += 1;
    }
    let t = std::str::from_utf8(&b[s..*i]).map_err(|_| "utf8")?;
    t.parse::<f64>()
        .map(Json::Num)
        .map_err(|_| format!("bad number {:?}", t))
}

fn parse_str(b: &[u8], i: &mut usize) -> Result<String, String> {
    // assumes b[*i] == '"'
    *i += 1;
    let mut out = String::new();
    while *i < b.len() {
        match b[*i] {
            b'"' => {
                *i += 1;
                return Ok(out);
            }
            b'\\' => {
                *i += 1;
                if *i >= b.len() {
                    break;
                }
                match b[*i] {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b't' => out.push('\t'),
                    b'r' => out.push('\r'),
                    b'b' => out.push('\u{8}'),
                    b'f' => out.push('\u{c}'),
                    b'u' => {
                        let h = std::str::from_utf8(&b[*i + 1..*i + 5]).map_err(|_| "utf8")?;
                        let cp = u32::from_str_radix(h, 16).map_err(|_| "hex")?;
                        if let Some(c) = char::from_u32(cp) {
                            out.push(c);
                        }
                        *i += 4;
                    }
                    _ => return Err("bad escape".into()),
                }
                *i += 1;
            }
            _ => {
                let s = *i;
                while *i < b.len() && b[*i] != b'"' && b[*i] != b'\\' {
                    *i += 1;
                }
                out.push_str(std::str::from_utf8(&b[s..*i]).map_err(|_| "utf8")?);
            }
        }
    }
    Err("unterminated string".into())
}

fn parse_obj(b: &[u8], i: &mut usize) -> Result<Json, String> {
    *i += 1; // {
    let mut m = Vec::new();
    skip_ws(b, i);
    if *i < b.len() && b[*i] == b'}' {
        *i += 1;
        return Ok(Json::Obj(m));
    }
    loop {
        skip_ws(b, i);
        if *i >= b.len() || b[*i] != b'"' {
            return Err("expected key".into());
        }
        let k = parse_str(b, i)?;
        skip_ws(b, i);
        if *i >= b.len() || b[*i] != b':' {
            return Err("expected :".into());
        }
        *i += 1;
        let v = parse_value(b, i)?;
        m.push((k, v));
        skip_ws(b, i);
        if *i >= b.len() {
            return Err("unterminated obj".into());
        }
        match b[*i] {
            b',' => *i += 1,
            b'}' => {
                *i += 1;
                return Ok(Json::Obj(m));
            }
            _ => return Err(format!("expected , or }} at {}, got {:?}", i, b[*i] as char)),
        }
    }
}

fn parse_arr(b: &[u8], i: &mut usize) -> Result<Json, String> {
    *i += 1; // [
    let mut a = Vec::new();
    skip_ws(b, i);
    if *i < b.len() && b[*i] == b']' {
        *i += 1;
        return Ok(Json::Arr(a));
    }
    loop {
        let v = parse_value(b, i)?;
        a.push(v);
        skip_ws(b, i);
        if *i >= b.len() {
            return Err("unterminated arr".into());
        }
        match b[*i] {
            b',' => *i += 1,
            b']' => {
                *i += 1;
                return Ok(Json::Arr(a));
            }
            _ => return Err(format!("expected , or ] at {}", i)),
        }
    }
}

pub fn f3(v: Option<&Json>) -> [f32; 3] {
    let mut out = [0f32; 3];
    if let Some(a) = v.and_then(|x| x.as_arr()) {
        for i in 0..3 {
            if let Some(n) = a.get(i).and_then(|n| n.as_f64()) {
                out[i] = n as f32;
            }
        }
    }
    out
}

pub fn f4(v: Option<&Json>) -> [f32; 4] {
    let mut out = [1f32; 4];
    if let Some(a) = v.and_then(|x| x.as_arr()) {
        for i in 0..4 {
            if let Some(n) = a.get(i).and_then(|n| n.as_f64()) {
                out[i] = n as f32;
            }
        }
    }
    out
}
