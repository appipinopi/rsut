#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Value>),
    Object(Vec<(String, Value)>),
}

impl Value {
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Object(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(text) => Some(text),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&Vec<Value>> {
        match self {
            Value::Array(items) => Some(items),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&Vec<(String, Value)>> {
        match self {
            Value::Object(entries) => Some(entries),
            _ => None,
        }
    }

    pub fn str_at(&self, path: &[&str]) -> Option<String> {
        let mut current = self;
        for key in path {
            current = current.get(key)?;
        }
        current.as_str().map(|s| s.to_string())
    }

    pub fn string(text: &str) -> Value {
        Value::String(text.to_string())
    }
}

pub fn parse(text: &str) -> Option<Value> {
    let mut parser = Parser {
        chars: text.chars().collect(),
        pos: 0,
    };
    let value = parser.value()?;
    parser.skip_space();
    if parser.pos == parser.chars.len() {
        Some(value)
    } else {
        None
    }
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn next(&mut self) -> Option<char> {
        let ch = self.peek();
        if ch.is_some() {
            self.pos += 1;
        }
        ch
    }

    fn skip_space(&mut self) {
        while let Some(ch) = self.peek() {
            if ch.is_whitespace() {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn value(&mut self) -> Option<Value> {
        self.skip_space();
        match self.peek()? {
            '{' => self.object(),
            '[' => self.array(),
            '"' => self.string_value().map(Value::String),
            't' => self.keyword("true", Value::Bool(true)),
            'f' => self.keyword("false", Value::Bool(false)),
            'n' => self.keyword("null", Value::Null),
            _ => self.number(),
        }
    }

    fn keyword(&mut self, word: &str, value: Value) -> Option<Value> {
        for expected in word.chars() {
            if self.next()? != expected {
                return None;
            }
        }
        Some(value)
    }

    fn object(&mut self) -> Option<Value> {
        self.next();
        let mut entries = Vec::new();
        self.skip_space();
        if self.peek()? == '}' {
            self.next();
            return Some(Value::Object(entries));
        }
        loop {
            self.skip_space();
            if self.next()? != '"' {
                return None;
            }
            let key = self.string_body()?;
            self.skip_space();
            if self.next()? != ':' {
                return None;
            }
            let value = self.value()?;
            entries.push((key, value));
            self.skip_space();
            match self.next()? {
                ',' => continue,
                '}' => return Some(Value::Object(entries)),
                _ => return None,
            }
        }
    }

    fn array(&mut self) -> Option<Value> {
        self.next();
        let mut items = Vec::new();
        self.skip_space();
        if self.peek()? == ']' {
            self.next();
            return Some(Value::Array(items));
        }
        loop {
            let value = self.value()?;
            items.push(value);
            self.skip_space();
            match self.next()? {
                ',' => continue,
                ']' => return Some(Value::Array(items)),
                _ => return None,
            }
        }
    }

    fn string_value(&mut self) -> Option<String> {
        self.next();
        self.string_body()
    }

    fn string_body(&mut self) -> Option<String> {
        let mut text = String::new();
        loop {
            match self.next()? {
                '"' => return Some(text),
                '\\' => match self.next()? {
                    '"' => text.push('"'),
                    '\\' => text.push('\\'),
                    '/' => text.push('/'),
                    'n' => text.push('\n'),
                    't' => text.push('\t'),
                    'r' => text.push('\r'),
                    'b' => text.push('\u{8}'),
                    'f' => text.push('\u{c}'),
                    'u' => {
                        let mut code = 0u32;
                        for _ in 0..4 {
                            let digit = self.next()?.to_digit(16)?;
                            code = code * 16 + digit;
                        }
                        if (0xD800..0xDC00).contains(&code) {
                            if self.next()? != '\\' || self.next()? != 'u' {
                                return None;
                            }
                            let mut low = 0u32;
                            for _ in 0..4 {
                                let digit = self.next()?.to_digit(16)?;
                                low = low * 16 + digit;
                            }
                            let combined = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                            text.push(char::from_u32(combined)?);
                        } else {
                            text.push(char::from_u32(code)?);
                        }
                    }
                    _ => return None,
                },
                ch => text.push(ch),
            }
        }
    }

    fn number(&mut self) -> Option<Value> {
        let start = self.pos;
        while let Some(ch) = self.peek() {
            if ch.is_ascii_digit() || ch == '-' || ch == '+' || ch == '.' || ch == 'e' || ch == 'E' {
                self.pos += 1;
            } else {
                break;
            }
        }
        let text: String = self.chars[start..self.pos].iter().collect();
        text.parse().ok().map(Value::Number)
    }
}

pub fn quote(text: &str) -> String {
    let mut out = String::from("\"");
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if (ch as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

pub fn to_pretty(value: &Value) -> String {
    let mut out = String::new();
    write_value(value, 0, &mut out);
    out
}

fn write_value(value: &Value, indent: usize, out: &mut String) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
        Value::Number(number) => {
            if number.fract() == 0.0 && number.abs() < 1e15 {
                out.push_str(&format!("{}", *number as i64));
            } else {
                out.push_str(&format!("{}", number));
            }
        }
        Value::String(text) => out.push_str(&quote(text)),
        Value::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push_str("[\n");
            for (index, item) in items.iter().enumerate() {
                push_indent(indent + 1, out);
                write_value(item, indent + 1, out);
                if index + 1 < items.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            push_indent(indent, out);
            out.push(']');
        }
        Value::Object(entries) => {
            if entries.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push_str("{\n");
            for (index, (key, item)) in entries.iter().enumerate() {
                push_indent(indent + 1, out);
                out.push_str(&quote(key));
                out.push_str(": ");
                write_value(item, indent + 1, out);
                if index + 1 < entries.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            push_indent(indent, out);
            out.push('}');
        }
    }
}

fn push_indent(level: usize, out: &mut String) {
    for _ in 0..level {
        out.push_str("  ");
    }
}

pub fn obj(entries: Vec<(&str, Value)>) -> Value {
    Value::Object(entries.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

pub fn arr(items: Vec<Value>) -> Value {
    Value::Array(items)
}

pub fn num(value: u64) -> Value {
    Value::Number(value as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let source = "{\"name\": \"rsut\", \"items\": [1, 2.5, true, null], \"esc\": \"a\\nb\"}";
        let value = parse(source).expect("parses");
        assert_eq!(value.str_at(&["name"]).as_deref(), Some("rsut"));
        let again = parse(&to_pretty(&value)).expect("reparses");
        assert_eq!(value, again);
    }
}
