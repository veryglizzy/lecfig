//! Labels are Typst markup (schema 3): text as typed, math between dollars, a new line
//! for a line break. Figures written before schema 3 stored most labels as Typst math;
//! [`from_math`] converts those without changing how they look.

/// `x` as math inside a markup label: `R_1` → `$R_1$`. Empty stays empty.
pub fn math(x: &str) -> String {
    let x = x.trim();
    if x.is_empty() { String::new() } else { format!("${x}$") }
}

/// The formula of a label that is exactly one math formula: `$R_1$` → `R_1`.
pub fn as_math(label: &str) -> Option<&str> {
    let inner = label.trim().strip_prefix('$')?.strip_suffix('$')?;
    (!inner.is_empty() && !inner.contains('$')).then_some(inner)
}

/// Converts a label written as Typst math to markup with the same content, line by line:
/// a line that is a single quoted string becomes plain text, any other line a formula.
pub fn from_math(label: &str) -> String {
    label
        .split('\n')
        .map(|line| {
            let line = line.trim();
            match line.strip_prefix('"').and_then(|l| l.strip_suffix('"')) {
                Some(text) if !text.contains('"') => escape(text),
                _ => math(line),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Escapes what Typst markup would otherwise interpret, so `text` shows as typed.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    for (k, &c) in chars.iter().enumerate() {
        let special = matches!(c, '\\' | '*' | '_' | '#' | '$' | '[' | ']' | '<' | '>' | '@' | '`' | '~' | '/');
        // At the start of a line, = - + make headings and lists; "1." an enumeration.
        let at_start = k == 0 && matches!(c, '=' | '-' | '+');
        let enum_dot = c == '.' && k > 0 && chars[..k].iter().all(|d| d.is_ascii_digit());
        if special || at_start || enum_dot {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn math_wraps_formulas() {
        assert_eq!(math("R_1"), "$R_1$");
        assert_eq!(math("  "), "");
        assert_eq!(as_math("$R_1$"), Some("R_1"));
        assert_eq!(as_math("Regler"), None);
        assert_eq!(as_math("$a$ und $b$"), None);
    }

    #[test]
    fn old_math_labels_convert_line_by_line() {
        assert_eq!(from_math("R_1"), "$R_1$");
        assert_eq!(from_math("\"AC/DC\""), "AC\\/DC");
        assert_eq!(from_math("\"DC\"\n\"DC\""), "DC\nDC");
        assert_eq!(from_math("\"230 V\" \\ \"50 Hz\""), "$\"230 V\" \\ \"50 Hz\"$");
        assert_eq!(from_math("U_(a b)\n\"Last\""), "$U_(a b)$\nLast");
        assert_eq!(from_math(""), "");
    }

    #[test]
    fn escaping_keeps_text_literal() {
        assert_eq!(escape("P_Fe *2* #x"), "P\\_Fe \\*2\\* \\#x");
        assert_eq!(escape("- Soll"), "\\- Soll");
        assert_eq!(escape("1. Stufe"), "1\\. Stufe");
        assert_eq!(escape("a // b"), "a \\/\\/ b");
    }
}
