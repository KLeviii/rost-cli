//! Lexical term processing (FR-CX-2, ARCHITECTURE §6.1). Query text and
//! identifiers go through the same functions, so they meet in one form.

/// Small fixed English stop-word list, applied to query text only.
const STOP_WORDS: &[&str] = &[
    "a", "about", "all", "an", "and", "any", "are", "as", "at", "be", "by", "did", "do", "does",
    "for", "from", "how", "i", "in", "into", "is", "it", "its", "me", "my", "of", "on", "or",
    "our", "some", "that", "the", "these", "this", "those", "to", "was", "we", "what", "when",
    "where", "which", "who", "why", "with", "you",
];

/// Split an identifier or text into lower-case words: on non-alphanumeric
/// characters, at camelCase boundaries (`saveWorkOrder` → save, work, order)
/// and before the last capital of an acronym (`HTTPServer` → http, server).
pub fn split(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    for chunk in text.split(|c: char| !c.is_alphanumeric()) {
        let chars: Vec<char> = chunk.chars().collect();
        let mut start = 0;
        for i in 1..chars.len() {
            let (prev, cur) = (chars[i - 1], chars[i]);
            let next_lower = chars.get(i + 1).is_some_and(|c| c.is_lowercase());
            let boundary = (prev.is_lowercase() && cur.is_uppercase())
                || (prev.is_uppercase() && cur.is_uppercase() && next_lower)
                || (prev.is_alphabetic() != cur.is_alphabetic());
            if boundary {
                words.push(chars[start..i].iter().collect::<String>());
                start = i;
            }
        }
        if start < chars.len() {
            words.push(chars[start..].iter().collect::<String>());
        }
    }
    words
        .into_iter()
        .map(|w| w.to_lowercase())
        .filter(|w| !w.is_empty())
        .collect()
}

/// Light suffix stripping (`-s`, `-es`, `-ing`, `-ed`, then a final `-e`),
/// so `save`, `saves`, `saving` and `saved` all become `sav`. Short words are
/// left alone.
pub fn stem(word: &str) -> String {
    let n = word.chars().count();
    let cut = |suffix: &str| word[..word.len() - suffix.len()].to_string();
    let mut w = if n > 5 && word.ends_with("ing") {
        cut("ing")
    } else if n > 4 && word.ends_with("ed") {
        cut("ed")
    } else if n > 4 && word.ends_with("es") {
        cut("es")
    } else if n > 3 && word.ends_with('s') && !word.ends_with("ss") {
        cut("s")
    } else {
        word.to_string()
    };
    if w.chars().count() > 3 && w.ends_with('e') {
        w.pop();
    }
    w
}

/// Terms of a query: split, stop-words dropped, stemmed, duplicates removed
/// (first occurrence kept).
pub fn query_terms(text: &str) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    for word in split(text) {
        if STOP_WORDS.contains(&word.as_str()) {
            continue;
        }
        let term = stem(&word);
        if !terms.contains(&term) {
            terms.push(term);
        }
    }
    terms
}

/// Terms of an identifier or path segment: split and stemmed, no stop-words removed.
pub fn name_terms(name: &str) -> Vec<String> {
    split(name).iter().map(|w| stem(w)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_identifiers() {
        assert_eq!(split("saveWorkOrder"), ["save", "work", "order"]);
        assert_eq!(split("work_order-id"), ["work", "order", "id"]);
        assert_eq!(split("HTTPServer"), ["http", "server"]);
        assert_eq!(split("parseHTML5Doc"), ["parse", "html", "5", "doc"]);
        assert_eq!(split("src/lang/mod.rs"), ["src", "lang", "mod", "rs"]);
        assert_eq!(split("  "), Vec::<String>::new());
        assert_eq!(split("größeBerechnen"), ["größe", "berechnen"]);
    }

    #[test]
    fn stems_meet_in_one_form() {
        for group in [
            &["save", "saves", "saving", "saved"][..],
            &["order", "orders"],
            &["class", "classes"],
            &["process", "processing", "processed"],
        ] {
            let stems: Vec<String> = group.iter().map(|w| stem(w)).collect();
            assert!(
                stems.windows(2).all(|p| p[0] == p[1]),
                "{group:?} -> {stems:?}"
            );
        }
        for short in ["id", "is", "use", "go", "bus", "css"] {
            assert_eq!(stem(short), short);
        }
    }

    #[test]
    fn query_terms_drop_stop_words_and_duplicates() {
        assert_eq!(
            query_terms("Where is the work order saved? saveWorkOrder"),
            ["work", "order", "sav"]
        );
        assert!(query_terms("the of and").is_empty());
    }
}
