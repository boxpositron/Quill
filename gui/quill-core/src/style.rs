//! A writing-style profile measured from samples, on this machine and without AI.
//!
//! [`analyze`] counts how the samples are written (sentence length, contractions, person,
//! adverbs, passive voice, dashes, vocabulary) and turns the counts into the profile shape
//! `workspace::style_instructions` reads: `{"voice", "rules", "avoid", "traits"}`, plus the
//! measurements under `stats`. The same samples always give the same profile.

#[cfg(test)]
mod tests;
mod text;

use serde_json::{json, Value};
use text::{is_adverb, is_contraction, tally, FIRST, HEDGES, SECOND};

fn mean(values: &[usize]) -> f64 {
    values.iter().sum::<usize>() as f64 / values.len().max(1) as f64
}

fn spread(values: &[usize]) -> f64 {
    let m = mean(values);
    (values.iter().map(|&v| (v as f64 - m).powi(2)).sum::<f64>() / values.len().max(1) as f64)
        .sqrt()
}

/// Maps `x` from `lo..hi` onto `0..1`.
fn scale(x: f64, lo: f64, hi: f64) -> f64 {
    ((x - lo) / (hi - lo)).clamp(0.0, 1.0)
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn average(parts: &[f64]) -> f64 {
    parts.iter().sum::<f64>() / parts.len() as f64
}

fn level(x: f64, low: &'static str, middle: &'static str, high: &'static str) -> &'static str {
    if x < 0.4 {
        low
    } else if x > 0.6 {
        high
    } else {
        middle
    }
}

/// A style profile found from `samples`: measured `stats`, `traits` from 0 to 1 (formality,
/// warmth, density, directness) and a suggested `voice`, `rules` and `avoid`. Samples with
/// no words give an empty profile.
pub fn analyze(samples: &[String]) -> Value {
    let t = tally(samples);
    let total = t.words.len() as f64;
    if total == 0.0 {
        return json!({ "voice": "", "rules": [], "avoid": [], "traits": {}, "stats": { "words": 0 } });
    }
    let sentences = t.sentence_words.len() as f64;
    let per100 = |n: usize| n as f64 * 100.0 / total;
    // "I'd" and "you'll" count by the word before the apostrophe.
    let count = |list: &[&str]| {
        t.words
            .iter()
            .filter(|w| list.contains(&w.split('\'').next().unwrap_or_default()))
            .count()
    };
    let (sentence_mean, sentence_sd) = (mean(&t.sentence_words), spread(&t.sentence_words));
    let word_length = t.words.iter().map(|w| w.chars().count()).sum::<usize>() as f64 / total;
    let contractions = per100(t.words.iter().filter(|w| is_contraction(w)).count());
    let person = per100(count(&FIRST) + count(&SECOND));
    let you = per100(count(&SECOND));
    let adverbs = per100(t.words.iter().filter(|w| is_adverb(w)).count());
    let hedges = per100(count(&HEDGES));
    let (questions, exclamations, passive) = (
        t.questions as f64 / sentences,
        t.exclamations as f64 / sentences,
        t.passive as f64 / sentences,
    );
    let unique = t
        .words
        .iter()
        .collect::<std::collections::BTreeSet<_>>()
        .len() as f64;
    let richness = unique / total.sqrt();

    let formality = average(&[
        1.0 - scale(contractions, 0.0, 4.0),
        1.0 - scale(person, 0.0, 8.0),
        scale(word_length, 4.0, 5.2),
        scale(sentence_mean, 10.0, 24.0),
        1.0 - scale(questions, 0.0, 0.3),
    ]);
    let warmth = average(&[
        scale(person, 0.0, 10.0),
        scale(contractions, 0.0, 4.0),
        scale(exclamations, 0.0, 0.2),
        scale(questions, 0.0, 0.3),
    ]);
    let density = average(&[
        scale(sentence_mean, 8.0, 28.0),
        scale(word_length, 4.0, 5.4),
        scale(richness, 5.0, 11.0),
    ]);
    let directness = average(&[
        1.0 - scale(passive, 0.0, 0.35),
        1.0 - scale(adverbs, 0.0, 6.0),
        1.0 - scale(sentence_mean, 10.0, 30.0),
        1.0 - scale(hedges, 0.0, 3.0),
    ]);

    let voice = format!(
        "A {}, {} voice with {} sentences, written {}.",
        level(formality, "conversational", "balanced", "formal"),
        level(warmth, "reserved", "measured", "warm"),
        level(density, "short, plain", "medium-length", "long, dense"),
        level(
            directness,
            "with care and qualification",
            "plainly",
            "directly"
        ),
    );
    let mut rules = vec![
        format!(
            "Keep sentences around {:.0} words, between about {:.0} and {:.0}.",
            sentence_mean,
            (sentence_mean - sentence_sd).max(3.0),
            sentence_mean + sentence_sd
        ),
        format!(
            "Keep paragraphs near {:.0} words.",
            mean(&t.paragraph_words)
        ),
        if contractions >= 1.5 {
            "Use contractions freely."
        } else {
            "Write out contractions in full."
        }
        .to_string(),
    ];
    if you >= 1.0 {
        rules.push("Speak to the reader as \"you\".".into());
    }
    if questions >= 0.05 {
        rules.push("Ask the reader a question now and then.".into());
    }
    let mut avoid = Vec::new();
    if passive < 0.1 {
        avoid.push("Passive voice.".to_string());
    }
    if adverbs < 1.5 {
        avoid.push("Adverbs ending in -ly.".into());
    }
    if hedges < 0.5 {
        avoid.push("Hedging words such as maybe, perhaps and somewhat.".into());
    }
    if t.semicolons == 0 {
        avoid.push("Semicolons.".into());
    }
    if t.dashes == 0 {
        avoid.push("Em and en dashes.".into());
    }
    avoid.push(format!(
        "Sentences longer than {:.0} words.",
        sentence_mean + 2.0 * sentence_sd
    ));

    json!({
        "voice": voice,
        "rules": rules,
        "avoid": avoid,
        "traits": {
            "formality": round2(formality),
            "warmth": round2(warmth),
            "density": round2(density),
            "directness": round2(directness),
        },
        "stats": {
            "samples": samples.len(),
            "words": t.words.len(),
            "sentences": t.sentence_words.len(),
            "paragraphs": t.paragraph_words.len(),
            "sentence_length_mean": round2(sentence_mean),
            "sentence_length_spread": round2(sentence_sd),
            "words_per_paragraph": round2(mean(&t.paragraph_words)),
            "average_word_length": round2(word_length),
            "contractions_per_100_words": round2(contractions),
            "question_share": round2(questions),
            "first_and_second_person_per_100_words": round2(person),
            "adverbs_per_100_words": round2(adverbs),
            "passive_share": round2(passive),
            "dashes_per_1000_words": round2(t.dashes as f64 * 1000.0 / total),
            "semicolons_per_1000_words": round2(t.semicolons as f64 * 1000.0 / total),
            "vocabulary_richness": round2(richness),
        },
    })
}
