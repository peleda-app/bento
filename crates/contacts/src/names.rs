use bento_text::fold_str;

pub(crate) const MAX_NAME_WORDS: usize = 4;
const MAX_VARIANTS: usize = 16;

/// The folded words of a display name: letters only, at most [`MAX_NAME_WORDS`]; `None` when the
/// name holds a digit, `@` or more words (an address or a phrase, not a name).
pub(crate) fn name_words(name: &str) -> Option<Vec<String>> {
    let folded = fold_str(name);
    if folded.chars().any(|c| c.is_ascii_digit() || c == '@') {
        return None;
    }
    let words: Vec<String> = folded
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect();
    (!words.is_empty() && words.len() <= MAX_NAME_WORDS).then_some(words)
}

/// The order-insensitive key of a name: its words sorted and joined by a space, each word in its
/// first Latin transliteration, so `Анна Петрова` and `Petrova Anna` share a key.
pub(crate) fn name_key(words: &[String]) -> String {
    let mut latin: Vec<String> = words
        .iter()
        .map(|w| variants(w).into_iter().next().unwrap_or_default())
        .collect();
    latin.sort();
    latin.join(" ")
}

fn options(c: char) -> &'static [&'static str] {
    match c {
        'а' => &["a"],
        'б' => &["b"],
        'в' => &["v"],
        'г' => &["g"],
        'д' => &["d"],
        'е' | 'ё' | 'э' => &["e"],
        'ж' => &["zh"],
        'з' => &["z"],
        'и' => &["i"],
        'й' => &["y", "i"],
        'к' => &["k"],
        'л' => &["l"],
        'м' => &["m"],
        'н' => &["n"],
        'о' => &["o"],
        'п' => &["p"],
        'р' => &["r"],
        'с' => &["s"],
        'т' => &["t"],
        'у' => &["u"],
        'ф' => &["f"],
        'х' => &["kh", "h"],
        'ц' => &["ts", "c"],
        'ч' => &["ch"],
        'ш' => &["sh"],
        'щ' => &["shch", "sch"],
        'ъ' | 'ь' => &[""],
        'ы' => &["y"],
        'ю' => &["yu", "iu"],
        'я' => &["ya", "ia", "a"],
        'і' => &["i"],
        'ї' => &["yi", "i"],
        'є' => &["ye", "ie"],
        'ґ' => &["g"],
        _ => &[],
    }
}

/// Latin spellings of a folded word: ASCII words as they are, Cyrillic words through a small
/// transliteration table with common alternatives, at most 16; letters of other scripts give
/// the word unchanged (it then only matches itself).
pub(crate) fn variants(word: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    for c in word.chars() {
        let opts = options(c);
        if opts.is_empty() {
            for v in &mut out {
                v.push(c);
            }
            continue;
        }
        let mut next = Vec::new();
        for v in &out {
            for o in opts {
                if next.len() < MAX_VARIANTS {
                    next.push(format!("{v}{o}"));
                }
            }
        }
        out = next;
    }
    out
}

fn token_matches(token: &str, word_variants: &[String]) -> Option<bool> {
    if word_variants.iter().any(|v| v == token) {
        return Some(true);
    }
    let initial = token.chars().count() == 1
        && word_variants
            .iter()
            .any(|v| v.chars().next().is_some_and(|c| token.starts_with(c)));
    initial.then_some(false)
}

/// Whether the local part of an address is written from the name's words: every letter group of
/// the local part (split at `.`, `_`, `-`, `+` and digits) is a whole word or the initial of a
/// distinct word of the name, at least one is a whole word of three or more letters; or the local
/// part is two such pieces glued together (`apetrova`, `annap`).
pub(crate) fn local_matches(local: &str, words: &[String]) -> bool {
    let local = local.to_ascii_lowercase();
    let tokens: Vec<&str> = local
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.is_empty() || tokens.len() > words.len() {
        return false;
    }
    let all: Vec<Vec<String>> = words.iter().map(|w| variants(w)).collect();
    if assign(&tokens, &all, &mut vec![false; all.len()], false) {
        return true;
    }
    if let [only] = tokens.as_slice() {
        for (i, a) in all.iter().enumerate() {
            for (j, b) in all.iter().enumerate() {
                if i == j {
                    continue;
                }
                for va in a {
                    let heads: [&str; 2] = [va.as_str(), va.get(..1).unwrap_or_default()];
                    for head in heads {
                        if let Some(rest) = only.strip_prefix(head)
                            && !rest.is_empty()
                            && b.iter()
                                .any(|vb| vb == rest || (rest.len() == 1 && vb.starts_with(rest)))
                            && (head.len() >= 3 || rest.len() >= 3)
                        {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}

fn assign(tokens: &[&str], words: &[Vec<String>], used: &mut Vec<bool>, full: bool) -> bool {
    let Some((first, rest)) = tokens.split_first() else {
        return full;
    };
    for i in 0..words.len() {
        if used[i] {
            continue;
        }
        if let Some(whole) = token_matches(first, &words[i]) {
            used[i] = true;
            let long = whole && first.len() >= 3;
            if assign(rest, words, used, full || long) {
                return true;
            }
            used[i] = false;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn w(name: &str) -> Vec<String> {
        name_words(name).unwrap()
    }

    #[test]
    fn keys_ignore_order_script_and_case() {
        assert_eq!(name_key(&w("Анна Петрова")), name_key(&w("petrova ANNA")));
        assert_ne!(name_key(&w("Anna Petrova")), name_key(&w("Anna Petrov")));
        assert_eq!(name_words("Support 24/7"), None);
        assert_eq!(name_words("anna@example.com"), None);
        assert_eq!(name_words("A B C D E"), None);
    }

    #[test]
    fn local_parts() {
        let anna = w("Анна Петрова");
        for ok in [
            "anna",
            "a.petrova",
            "petrova.a",
            "anna_petrova",
            "apetrova",
            "annap",
            "anna.petrova2",
        ] {
            assert!(local_matches(ok, &anna), "{ok}");
        }
        for bad in [
            "ap",
            "a",
            "petrov",
            "sales",
            "anna.ivanova",
            "an",
            "a.p",
            "info",
        ] {
            assert!(!local_matches(bad, &anna), "{bad}");
        }
        assert!(local_matches("m.khan", &w("Мария Хан")));
        assert!(
            local_matches("mariakh", &w("Мария Хан"))
                || local_matches("maria.khan", &w("Мария Хан"))
        );
        assert!(local_matches("yulia", &w("Юлия Смирнова")));
        assert!(local_matches("iulia.smirnova", &w("Юлия Смирнова")));
    }

    proptest! {
        #[test]
        fn never_panics(name in "\\PC{0,40}", local in "\\PC{0,30}") {
            if let Some(words) = name_words(&name) {
                let _ = local_matches(&local, &words);
                let _ = name_key(&words);
            }
        }
    }
}
