//! Word's Change Case: each way of writing text maps every character to one character, so
//! the text keeps its length and each character keeps its marks.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Case {
    Sentence,
    Lower,
    Upper,
    Title,
    Toggle,
}

impl Case {
    pub const ALL: [Case; 5] = [Case::Sentence, Case::Lower, Case::Upper, Case::Title, Case::Toggle];

    pub fn label(self) -> &'static str {
        match self {
            Case::Sentence => "Sentence case.",
            Case::Lower => "lowercase",
            Case::Upper => "UPPERCASE",
            Case::Title => "Capitalize Each Word",
            Case::Toggle => "tOGGLE cASE",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Case::Sentence => "case-sentence",
            Case::Lower => "case-lower",
            Case::Upper => "case-upper",
            Case::Title => "case-title",
            Case::Toggle => "case-toggle",
        }
    }
}

/// `c` in the other case when that is one character (`ß` has no one-character capital,
/// so it stays).
fn upper(c: char) -> char {
    let mut it = c.to_uppercase();
    match (it.next(), it.next()) {
        (Some(u), None) => u,
        _ => c,
    }
}

fn lower(c: char) -> char {
    let mut it = c.to_lowercase();
    match (it.next(), it.next()) {
        (Some(l), None) => l,
        _ => c,
    }
}

/// `text` written as `case`, with as many characters as it had.
pub fn convert(text: &str, case: Case) -> String {
    match case {
        Case::Lower => text.chars().map(lower).collect(),
        Case::Upper => text.chars().map(upper).collect(),
        Case::Toggle => text
            .chars()
            .map(|c| {
                if c.is_uppercase() {
                    lower(c)
                } else if c.is_lowercase() {
                    upper(c)
                } else {
                    c
                }
            })
            .collect(),
        Case::Title => {
            let mut out = String::with_capacity(text.len());
            let mut prev: Option<char> = None;
            for c in text.chars() {
                let starts = prev.is_none_or(|p| !p.is_alphanumeric() && p != '\'' && p != '\u{2019}');
                out.push(if starts { upper(c) } else { c });
                prev = Some(c);
            }
            out
        }
        Case::Sentence => {
            let mut out = String::with_capacity(text.len());
            let mut capital = true;
            for c in text.chars() {
                if capital && c.is_alphabetic() {
                    out.push(upper(c));
                    capital = false;
                } else {
                    out.push(lower(c));
                }
                if matches!(c, '.' | '!' | '?') {
                    capital = true;
                } else if c.is_alphanumeric() {
                    capital = false;
                }
            }
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_case_writes_the_text_as_word_does() {
        let text = "hELLO wORLD. it's a DAY! really? yes";
        assert_eq!(convert(text, Case::Sentence), "Hello world. It's a day! Really? Yes");
        assert_eq!(convert(text, Case::Lower), "hello world. it's a day! really? yes");
        assert_eq!(convert(text, Case::Upper), "HELLO WORLD. IT'S A DAY! REALLY? YES");
        assert_eq!(convert(text, Case::Title), "HELLO WORLD. It's A DAY! Really? Yes");
        assert_eq!(convert(text, Case::Toggle), "Hello World. IT'S A day! REALLY? YES");
    }

    #[test]
    fn length_never_changes() {
        for case in Case::ALL {
            let text = "Straße ǆ İstanbul ÉCOLE";
            assert_eq!(convert(text, case).chars().count(), text.chars().count(), "{case:?}");
        }
        assert_eq!(convert("Straße", Case::Upper), "STRAßE");
    }
}
