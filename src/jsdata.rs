//! O firmware não tem API JSON: os dados vêm como `new Ctor("a","b")` dentro de
//! JavaScript. Aqui os argumentos são casados com os nomes da assinatura do construtor.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::{Captures, Regex};

pub type Record = HashMap<String, String>;

static ARG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"^\s*(?:"((?:[^"\\]|\\(?s:.))*)"|'((?:[^'\\]|\\(?s:.))*)'|([\w.-]+))\s*([,)])"#).unwrap()
});
static ESCAPE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)\\(?:x([0-9a-fA-F]{2})|u([0-9a-fA-F]{4})|(.))").unwrap());

pub fn unescape(text: &str) -> String {
    let out = ESCAPE.replace_all(text, |m: &Captures| {
        if let Some(hex) = m.get(1).or(m.get(2)) {
            let code = u32::from_str_radix(hex.as_str(), 16).unwrap_or(0xFFFD);
            return char::from_u32(code).unwrap_or('\u{FFFD}').to_string();
        }
        match &m[3] {
            "n" => "\n".into(),
            "r" => "\r".into(),
            "t" => "\t".into(),
            other => other.to_string(),
        }
    });
    // \xNN são bytes UTF-8, então "ã" chega como \xc3\xa3.
    out.chars()
        .map(|c| u8::try_from(u32::from(c)).ok())
        .collect::<Option<Vec<u8>>>()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .unwrap_or_else(|| out.into_owned())
}

pub fn signature(source: &str, ctor: &str) -> Vec<String> {
    let re = Regex::new(&format!(r"function\s+{}\s*\(([^)]*)\)", regex::escape(ctor))).unwrap();
    re.captures(source).map(|m| m[1].split(',').map(|p| p.trim().to_string()).collect()).unwrap_or_default()
}

pub fn records(source: &str, ctor: &str) -> Vec<Record> {
    records_with(source, ctor, &signature(source, ctor))
}

pub fn records_with<S: AsRef<str>>(source: &str, ctor: &str, names: &[S]) -> Vec<Record> {
    let start = Regex::new(&format!(r"\bnew\s+{}\(", regex::escape(ctor))).unwrap();
    let mut result = Vec::new();
    for m in start.find_iter(source) {
        let mut rest = &source[m.end()..];
        let mut values = Vec::new();
        while let Some(arg) = ARG.captures(rest) {
            let raw = arg.get(1).or(arg.get(2)).or(arg.get(3)).map_or("", |v| v.as_str());
            values.push(unescape(raw));
            if &arg[4] == ")" {
                result.push(names.iter().map(|n| n.as_ref().to_string()).zip(values).collect());
                break;
            }
            rest = &rest[arg[0].len()..];
        }
    }
    result
}

/// Última atribuição literal não vazia de `var name = '...'`.
pub fn variable(source: &str, name: &str) -> Option<String> {
    let re = Regex::new(&format!(r#"\bvar\s+{}\s*=\s*['"]([^'"]+)['"]"#, regex::escape(name))).unwrap();
    re.captures_iter(source).last().map(|m| unescape(&m[1]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_arguments_and_escapes() {
        assert_eq!(unescape(r"Jo\xc3\xa3o\x27s"), "João's");
        assert_eq!(unescape(r"\u00e9 – ok"), "é – ok");
        let src = "function P(a, b,\n c) {} new P(\"x,)\\\"y\", 'z', 3), new P(var1 + 1)";
        let expected: Record =
            [("a", "x,)\"y"), ("b", "z"), ("c", "3")].map(|(k, v)| (k.to_string(), v.to_string())).into();
        assert_eq!(records(src, "P"), [expected]);
        assert_eq!(variable("var up = '10'; var up = '';", "up").as_deref(), Some("10"));
    }
}
