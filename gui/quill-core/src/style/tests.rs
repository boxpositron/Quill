use super::*;
use crate::workspace::{style_instructions, WritingStyle};

const CASUAL: &str = "Hey, you don't need a plan to start. I'd just write the first line and see what happens! \
    Why wait? You'll fix it later, and honestly it's fun.\n\nWe all get stuck sometimes. I know I do. \
    So take a breath, grab a coffee, and try again. What's the worst that could happen?";
const FORMAL: &str = "The committee was convened to evaluate the proposed amendments; its findings were \
    subsequently documented and submitted for review. Furthermore, the implementation of the revised \
    procedures was considered necessary in order to ensure consistent compliance across all participating \
    institutions.\n\nConsequently, it is recommended that the framework be thoroughly examined by the \
    relevant authorities before any additional measures are adopted.";

fn profile(text: &str) -> Value {
    analyze(&[text.to_string()])
}

fn trait_of(profile: &Value, name: &str) -> f64 {
    profile["traits"][name].as_f64().expect("trait")
}

fn stat(profile: &Value, name: &str) -> f64 {
    profile["stats"][name].as_f64().expect("stat")
}

#[test]
fn contrasting_samples_measure_and_score_apart() {
    let (casual, formal) = (profile(CASUAL), profile(FORMAL));
    assert!(stat(&casual, "contractions_per_100_words") > 5.0);
    assert_eq!(stat(&formal, "contractions_per_100_words"), 0.0);
    assert!(stat(&casual, "question_share") > 0.2 && stat(&formal, "question_share") == 0.0);
    assert!(
        stat(&casual, "sentence_length_mean") < 8.0 && stat(&formal, "sentence_length_mean") > 18.0
    );
    assert!(stat(&formal, "passive_share") > 0.5 && stat(&casual, "passive_share") == 0.0);
    assert!(
        stat(&formal, "semicolons_per_1000_words") > 0.0
            && stat(&casual, "semicolons_per_1000_words") == 0.0
    );
    assert!(stat(&formal, "average_word_length") > stat(&casual, "average_word_length") + 1.0);
    assert!(stat(&casual, "first_and_second_person_per_100_words") > 10.0);
    assert!(trait_of(&formal, "formality") > trait_of(&casual, "formality") + 0.3);
    assert!(trait_of(&casual, "warmth") > trait_of(&formal, "warmth") + 0.3);
    assert!(trait_of(&formal, "density") > trait_of(&casual, "density") + 0.3);
    assert!(trait_of(&casual, "directness") > trait_of(&formal, "directness") + 0.3);
}

#[test]
fn rules_and_avoid_follow_the_measurements() {
    let rules = |p: &Value| p["rules"].to_string();
    assert!(rules(&profile(CASUAL)).contains("Use contractions freely."));
    assert!(rules(&profile(CASUAL)).contains("\\\"you\\\""));
    assert!(rules(&profile(FORMAL)).contains("Write out contractions in full."));
    assert!(profile(CASUAL)["avoid"]
        .to_string()
        .contains("Passive voice."));
    assert!(!profile(FORMAL)["avoid"]
        .to_string()
        .contains("Passive voice."));
    assert!(profile(CASUAL)["voice"]
        .as_str()
        .expect("voice")
        .starts_with("A conversational"));
    assert!(profile(FORMAL)["voice"]
        .as_str()
        .expect("voice")
        .starts_with("A formal"));
}

#[test]
fn the_profile_is_deterministic_and_reads_as_style_instructions() {
    let samples = vec![CASUAL.to_string(), FORMAL.to_string()];
    assert_eq!(analyze(&samples), analyze(&samples));
    let style = WritingStyle {
        name: "Mixed".into(),
        profile: analyze(&samples),
        ..Default::default()
    };
    let text = style_instructions(&style);
    assert!(
        text.contains("Voice: A ")
            && text.contains("Do:\n- Keep sentences")
            && text.contains("Traits: ")
    );
}

#[test]
fn no_words_make_an_empty_profile() {
    let empty = analyze(&["  ".to_string(), "...".to_string()]);
    assert_eq!(empty["voice"], "");
    assert_eq!(empty["traits"], json!({}));
    assert_eq!(analyze(&[]), empty);
}
