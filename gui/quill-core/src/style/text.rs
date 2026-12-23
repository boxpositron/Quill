//! Counting what a writer's samples do: words, sentences, paragraphs, and the phrasings the
//! style profile is built from.

const BE: [&str; 8] = ["am", "is", "are", "was", "were", "be", "been", "being"];
const IRREGULAR: [&str; 20] = [
    "written", "made", "done", "given", "taken", "seen", "known", "shown", "found", "built",
    "held", "kept", "sent", "told", "chosen", "broken", "spoken", "thrown", "paid", "lost",
];
const NOT_ADVERBS: [&str; 14] = [
    "only", "family", "early", "likely", "friendly", "lovely", "lonely", "apply", "reply",
    "supply", "assembly", "july", "italy", "belly",
];
pub(super) const HEDGES: [&str; 12] = [
    "maybe",
    "perhaps",
    "somewhat",
    "quite",
    "rather",
    "seems",
    "might",
    "possibly",
    "probably",
    "fairly",
    "apparently",
    "arguably",
];
pub(super) const FIRST: [&str; 8] = ["i", "me", "my", "mine", "myself", "we", "us", "our"];
pub(super) const SECOND: [&str; 4] = ["you", "your", "yours", "yourself"];
const CONTRACTION_ENDS: [&str; 6] = ["n't", "'re", "'ve", "'ll", "'m", "'d"];
const CONTRACTION_STEMS: [&str; 9] = [
    "it", "that", "there", "what", "he", "she", "let", "here", "who",
];

/// Counts per sentence, paragraph and word, gathered over every sample.
#[derive(Default)]
pub(super) struct Tally {
    pub(super) sentence_words: Vec<usize>,
    pub(super) paragraph_words: Vec<usize>,
    pub(super) words: Vec<String>,
    pub(super) questions: usize,
    pub(super) exclamations: usize,
    pub(super) passive: usize,
    pub(super) dashes: usize,
    pub(super) semicolons: usize,
}

fn words_of(text: &str) -> Vec<String> {
    text.replace('’', "'")
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .map(|w| w.trim_matches('\''))
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn is_terminator(c: char) -> bool {
    matches!(c, '.' | '!' | '?' | '…')
}

/// Sentences of a paragraph: a run of `.`, `!` or `?` (with closing quotes) before a space.
fn sentences(paragraph: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut start, mut chars) = (0, paragraph.char_indices().peekable());
    while let Some((i, c)) = chars.next() {
        if !is_terminator(c) {
            continue;
        }
        let mut end = i + c.len_utf8();
        while let Some(&(j, next)) = chars.peek() {
            if !(is_terminator(next) || matches!(next, '"' | '\'' | '”' | '’' | ')')) {
                break;
            }
            end = j + next.len_utf8();
            chars.next();
        }
        if paragraph[end..]
            .chars()
            .next()
            .is_none_or(char::is_whitespace)
        {
            out.push(&paragraph[start..end]);
            start = end;
        }
    }
    out.push(&paragraph[start..]);
    out.into_iter()
        .map(str::trim)
        .filter(|s| s.chars().any(char::is_alphanumeric))
        .collect()
}

fn is_participle(word: &str) -> bool {
    (word.len() > 3 && word.ends_with("ed")) || IRREGULAR.contains(&word)
}

pub(super) fn is_adverb(word: &str) -> bool {
    word.len() > 4 && word.ends_with("ly") && !NOT_ADVERBS.contains(&word)
}

/// A form of "to be", then (after at most one adverb) a participle: "was written", "is quickly done".
fn is_passive(words: &[String]) -> bool {
    words.iter().enumerate().any(|(i, w)| {
        BE.contains(&w.as_str())
            && words.get(i + 1).is_some_and(|n| {
                is_participle(n)
                    || (is_adverb(n) && words.get(i + 2).is_some_and(|p| is_participle(p)))
            })
    })
}

pub(super) fn is_contraction(word: &str) -> bool {
    CONTRACTION_ENDS.iter().any(|end| word.ends_with(end))
        || word
            .strip_suffix("'s")
            .is_some_and(|stem| CONTRACTION_STEMS.contains(&stem))
}

pub(super) fn tally(samples: &[String]) -> Tally {
    let mut t = Tally::default();
    for sample in samples {
        t.dashes += sample.chars().filter(|c| matches!(c, '—' | '–')).count();
        t.semicolons += sample.matches(';').count();
        let text = sample.replace("\r\n", "\n");
        for paragraph in text.split("\n\n").map(str::trim).filter(|p| !p.is_empty()) {
            let all = words_of(paragraph);
            if all.is_empty() {
                continue;
            }
            t.paragraph_words.push(all.len());
            for sentence in sentences(paragraph) {
                let words = words_of(sentence);
                t.questions += sentence.contains('?') as usize;
                t.exclamations += sentence.contains('!') as usize;
                t.passive += is_passive(&words) as usize;
                t.sentence_words.push(words.len());
            }
            t.words.extend(all);
        }
    }
    t
}
