//! Keeps answers in the language of the question.
//!
//! Small models drift into the language of the library sources or of earlier
//! turns even though the system prompt says otherwise. When a question is
//! clearly English or Swedish, a short reminder in that language follows it,
//! as the last thing the model reads. Anything unclear is left untouched, so
//! questions in other languages behave as before.

/// Questions longer than this usually contain pasted text.
const LONG_PROMPT_WORDS: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Language {
    English,
    Swedish,
}

/// Words that settle the language on their own.
const ENGLISH: &[&str] = &[
    "the", "what", "how", "who", "why", "where", "which", "does", "did", "are", "were", "could", "should",
    "would", "you", "your", "about", "this", "from", "and", "tell", "explain", "describe", "summarize", "summarise",
];
/// Words that also exist in other languages; they only add weight.
const ENGLISH_WEAK: &[&str] = &[
    "is", "was", "of", "to", "in", "do", "can", "my", "for", "it", "has", "have", "me", "a", "an", "not", "with",
    "when", "that", "give", "i",
];
const SWEDISH: &[&str] = &[
    "och", "är", "vad", "hur", "varför", "varfor", "vem", "vilka", "vilken", "vilket", "när", "där", "inte", "jag",
    "också", "från", "för", "finns", "gör", "förklara", "forklara", "berätta", "beratta", "beskriv", "sammanfatta",
];
const SWEDISH_WEAK: &[&str] = &[
    "som", "på", "av", "att", "ett", "det", "kan", "man", "till", "med", "den", "en", "i", "om", "mig", "var",
    "har", "ska", "skriv", "ge",
];

/// A request that names a language decides for itself ("answer in Swedish",
/// "vad heter det på engelska").
const LANGUAGE_REQUESTS: &[&str] = &[
    "translate", "translation", "översätt", "översättning", "language", "språk", "språket", "english", "engelska",
    "swedish", "svenska", "german", "tyska", "french", "franska", "spanish", "spanska", "italian", "italienska",
    "norwegian", "norska", "danish", "danska", "finnish", "finska", "dutch", "nederländska", "polish", "polska",
    "russian", "ryska", "ukrainian", "ukrainska", "arabic", "arabiska", "latin",
];

fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn count(words: &[String], list: &[&str]) -> usize {
    words.iter().filter(|word| list.contains(&word.as_str())).count()
}

fn names_a_language(text: &str) -> bool {
    count(&words(text), LANGUAGE_REQUESTS) > 0
}

fn detect(text: &str) -> Option<Language> {
    let words = words(text);
    let (english, swedish) = (count(&words, ENGLISH), count(&words, SWEDISH));
    if words.len() > LONG_PROMPT_WORDS && english > 0 && swedish > 0 {
        return None;
    }
    let english_score = 2 * english + count(&words, ENGLISH_WEAK);
    let swedish_score = 2 * swedish + count(&words, SWEDISH_WEAK);
    match (english > 0, swedish > 0) {
        (true, true) if english_score == swedish_score => {
            // The question word comes first: "Vad betyder the?"
            let first = words.iter().find(|w| ENGLISH.contains(&w.as_str()) || SWEDISH.contains(&w.as_str()))?;
            Some(if ENGLISH.contains(&first.as_str()) { Language::English } else { Language::Swedish })
        }
        (true, _) if english_score > swedish_score => Some(Language::English),
        (_, true) if swedish_score > english_score => Some(Language::Swedish),
        _ => None,
    }
}

/// `prompt` followed by a reminder of the language to answer in, or `prompt`
/// itself when the language is unclear or the user asked for one. A question
/// without telling words ("Gustav Vasa?") follows the user's latest clear one.
///
/// `cite` adds a request to cite the library sources. Small models forget the
/// one in the system block, and earlier answers no longer show how it is done.
pub fn with_answer_language(prompt: &str, history: &[(String, String)], cite: bool) -> String {
    let mut turns = std::iter::once(prompt).chain(
        history.iter().rev().filter(|(role, _)| role != "assistant").map(|(_, text)| text.as_str()),
    );
    if turns.clone().any(names_a_language) {
        return prompt.to_string();
    }
    // A long question of unclear language must not inherit one.
    let language = if words(prompt).len() > LONG_PROMPT_WORDS { detect(prompt) } else { turns.find_map(detect) };
    let reminder = match (language, cite) {
        (Some(Language::English), false) => "(Answer in English.)",
        (Some(Language::English), true) => "(Answer in English. Cite the sources you use like this: [1].)",
        (Some(Language::Swedish), false) => "(Svara på svenska.)",
        (Some(Language::Swedish), true) => "(Svara på svenska. Ange källorna du använder så här: [1].)",
        (None, _) => return prompt.to_string(),
    };
    format!("{}\n\n{reminder}", prompt.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_clear_questions_only() {
        for text in ["How do glaciers melt?", "who was Gustav Vasa", "Explain photosynthesis", "What does \"och\" mean?"] {
            assert_eq!(detect(text), Some(Language::English), "{text}");
        }
        for text in ["Hur smälter glaciärer?", "vem var Gustav Vasa", "Förklara fotosyntes", "Vad betyder \"the\"?", "varfor ar himlen bla"] {
            assert_eq!(detect(text), Some(Language::Swedish), "{text}");
        }
        for text in [
            "Gustav Vasa",
            "",
            "Was ist Photosynthese und wie funktioniert sie?",
            "Wat is de hoofdstad van Zweden?",
            "Comment fonctionne la photosynthèse ?",
            "Hva kan man gjøre med det på vinteren?",
            "Hvordan smelter isbreer?",
            "¿Qué es la fotosíntesis?",
        ] {
            assert_eq!(detect(text), None, "{text}");
        }
    }

    #[test]
    fn pasted_text_in_another_language_is_not_guessed() {
        let swedish = "Glaciären är stor och den finns i norr. ".repeat(10);
        assert_eq!(detect(&format!("Summarize: {swedish}")), None);
        assert_eq!(detect(&swedish), Some(Language::Swedish));
        let history = [("user".to_string(), "Hur mår du?".to_string())];
        let prompt = format!("Summarize: {swedish}");
        assert_eq!(with_answer_language(&prompt, &history, false), prompt);
    }

    #[test]
    fn the_reminder_follows_the_question() {
        assert_eq!(with_answer_language("How do glaciers melt?\n", &[], false), "How do glaciers melt?\n\n(Answer in English.)");
        assert_eq!(with_answer_language("Hur smälter is?", &[], false), "Hur smälter is?\n\n(Svara på svenska.)");
        assert_eq!(with_answer_language("Wie schmilzt Eis?", &[], false), "Wie schmilzt Eis?");
    }

    #[test]
    fn answers_with_sources_are_asked_to_cite() {
        assert!(with_answer_language("How do glaciers melt?", &[], true).ends_with("(Answer in English. Cite the sources you use like this: [1].)"));
        assert!(with_answer_language("Hur smälter is?", &[], true).ends_with("(Svara på svenska. Ange källorna du använder så här: [1].)"));
        assert_eq!(with_answer_language("Wie schmilzt Eis?", &[], true), "Wie schmilzt Eis?");
    }

    #[test]
    fn follow_ups_use_the_users_turns_and_language_requests_win() {
        let turn = |role: &str, text: &str| (role.to_string(), text.to_string());
        let history = [
            turn("user", "Hur smälter is?"),
            turn("assistant", "Vad är is?"),
            turn("user", "How do glaciers melt?"),
            turn("assistant", "De smälter när det är varmt."),
        ];
        assert!(with_answer_language("Greenland?", &history, false).ends_with("(Answer in English.)"));
        assert!(with_answer_language("Och på Grönland?", &history, false).ends_with("(Svara på svenska.)"));

        for prompt in ["Can you answer in Swedish?", "Translate this: hej", "Vad heter glaciär på engelska?"] {
            assert_eq!(with_answer_language(prompt, &history, false), prompt);
        }
        let asked = [turn("user", "Please answer in Swedish from now on"), turn("assistant", "Visst!")];
        assert_eq!(with_answer_language("How do glaciers melt?", &asked, false), "How do glaciers melt?");
    }
}
