use bento_text::{fold_chars, is_cjk, is_invisible, is_mark};

/// The confusable prototype of one folded character: Cyrillic, Greek and Armenian letters and
/// Latin small capitals that look like Latin letters, the digits `0` and `1`, and the letters `i`
/// and `l` that read alike. Applied after folding, so case never matters (capitals that look
/// like another letter than their lowercase form are mapped before folding, by [`capital`]).
fn prototype(c: char) -> char {
    match c {
        '0' | 'о' | 'ο' | 'օ' | 'ᴏ' => 'o',
        '1' | 'i' | 'ı' | 'ɩ' | 'і' | 'ӏ' | 'ι' | 'ɪ' | 'ʟ' => 'l',
        'а' | 'α' | 'ɑ' | 'ᴀ' => 'a',
        'в' | 'β' | 'ʙ' => 'b',
        'с' | 'ϲ' | 'ᴄ' => 'c',
        'ԁ' | 'ᴅ' => 'd',
        'е' | 'ё' | 'ε' | 'ᴇ' => 'e',
        'ꜰ' => 'f',
        'ɡ' | 'ɢ' => 'g',
        'һ' | 'հ' | 'ʜ' => 'h',
        'ј' | 'ϳ' | 'ᴊ' => 'j',
        'к' | 'κ' | 'ᴋ' => 'k',
        'м' | 'ᴍ' => 'm',
        'н' => 'h',
        'п' | 'η' | 'ո' | 'ɴ' => 'n',
        'р' | 'ρ' | 'ᴘ' => 'p',
        'ԛ' => 'q',
        'г' | 'ʀ' => 'r',
        'ѕ' | 'ꜱ' => 's',
        'т' | 'τ' | 'ᴛ' => 't',
        'υ' | 'ս' | 'ᴜ' => 'u',
        'ν' | 'ᴠ' => 'v',
        'ω' | 'ԝ' | 'ᴡ' => 'w',
        'х' | 'χ' => 'x',
        'у' | 'γ' | 'ү' | 'ʏ' => 'y',
        'ᴢ' => 'z',
        other => other,
    }
}

/// The Latin letter a Greek or Cyrillic capital looks like, when that differs from what its
/// lowercase form looks like (`Η` reads as `H` while `η` reads as `n`).
fn capital(c: char) -> Option<char> {
    Some(match c {
        'Α' => 'a',
        'Β' => 'b',
        'Ε' => 'e',
        'Ζ' => 'z',
        'Η' => 'h',
        'Ι' => 'l',
        'Κ' => 'k',
        'Μ' => 'm',
        'Ν' => 'n',
        'Ο' => 'o',
        'Ρ' => 'p',
        'Τ' => 't',
        'Υ' => 'y',
        'Χ' => 'x',
        'Ϲ' => 'c',
        'Ϳ' => 'j',
        'Ү' => 'y',
        'Һ' => 'h',
        'Ԛ' => 'q',
        'Ԝ' => 'w',
        _ => return None,
    })
}

/// Appends the claim form of `text` to `out`: folded, invisible characters and combining marks
/// dropped (a joiner inside a name does not split it), confusables replaced by their prototype,
/// every run of other characters that are neither letters nor digits turned into one space,
/// every CJK character a word of its own. Reads at most `budget` characters of `text` and lowers
/// the budget by what it read; returns whether `text` had more. `out` always ends with a space
/// when anything was appended, and the caller starts it with one, so every word is enclosed in
/// spaces.
pub(crate) fn push_claim(text: &str, out: &mut String, budget: &mut usize) -> bool {
    let mut buf = [0u8; 4];
    let mut cut = false;
    for source in text.chars() {
        if *budget == 0 {
            cut = true;
            break;
        }
        *budget -= 1;
        if let Some(latin) = capital(source) {
            out.push(latin);
            continue;
        }
        for c in fold_chars(source.encode_utf8(&mut buf)) {
            if is_invisible(c) || is_mark(c) {
                continue;
            }
            if is_cjk(c) {
                if !out.ends_with(' ') {
                    out.push(' ');
                }
                out.push(c);
                out.push(' ');
            } else if c.is_alphanumeric() {
                out.push(prototype(c));
            } else if !out.ends_with(' ') {
                out.push(' ');
            }
        }
    }
    if !out.ends_with(' ') {
        out.push(' ');
    }
    cut
}

/// The claim form of a brand name, enclosed in spaces, and the number of letters it has.
pub(crate) fn name_pattern(name: &str) -> (String, usize) {
    let mut out = String::from(" ");
    let mut budget = usize::MAX;
    let _ = push_claim(name, &mut out, &mut budget);
    let letters = out.chars().filter(|c| c.is_alphabetic()).count();
    (out, letters)
}

/// The skeleton of an ASCII domain label: hyphens dropped, `0` read as `o`, `1` and `i` as `l`,
/// then `rn` as `m` and `vv` as `w`, left to right.
pub(crate) fn label_skeleton(label: &str) -> String {
    let mapped: Vec<char> = label
        .chars()
        .filter(|c| *c != '-')
        .map(|c| match c {
            '0' => 'o',
            '1' | 'i' => 'l',
            other => other,
        })
        .collect();
    let mut out = String::with_capacity(mapped.len());
    let mut i = 0;
    while i < mapped.len() {
        let pair = (mapped[i], mapped.get(i + 1).copied());
        match pair {
            ('r', Some('n')) => {
                out.push('m');
                i += 2;
            }
            ('v', Some('v')) => {
                out.push('w');
                i += 2;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// Every string made by deleting one character of `s`.
pub(crate) fn deletions(s: &str) -> Vec<String> {
    let chars: Vec<char> = s.chars().collect();
    (0..chars.len())
        .map(|skip| {
            chars
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != skip)
                .map(|(_, c)| *c)
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn claim(text: &str) -> String {
        let mut out = String::from(" ");
        let mut budget = usize::MAX;
        let _ = push_claim(text, &mut out, &mut budget);
        out
    }

    #[test]
    fn claims_fold_case_confusables_and_punctuation() {
        assert_eq!(claim("Northwind Bank"), " northwlnd bank ");
        assert_eq!(claim("NORTHWIND-BANK!"), " northwlnd bank ");
        assert_eq!(claim("N0rthw1nd Bank"), " northwlnd bank ");
        assert_eq!(claim("Nоrthwind Bаnk"), " northwlnd bank ");
        assert_eq!(claim("Margie’s Travel"), claim("Margie's Travel"));
        assert_eq!(claim("Нортвинд Банк"), claim("НОРТВИНД БАНК"));
        assert_eq!(claim("東京銀行です"), " 東 京 銀 行 で す ");
    }

    #[test]
    fn claim_budget_is_respected() {
        let mut out = String::from(" ");
        let mut budget = 5;
        assert!(push_claim("abcdefgh", &mut out, &mut budget));
        assert_eq!(out, " abcde ");
        assert_eq!(budget, 0);
        assert!(push_claim("more", &mut out, &mut budget));
        assert_eq!(out, " abcde ");
        let mut budget = 4;
        assert!(!push_claim("abcd", &mut String::from(" "), &mut budget));
        assert!(!push_claim("", &mut String::from(" "), &mut budget));
    }

    #[test]
    fn invisible_characters_and_marks_never_split_a_name() {
        for mark in [
            '\u{200D}',
            '\u{200C}',
            '\u{034F}',
            '\u{206A}',
            '\u{115F}',
            '\u{3164}',
            '\u{FFA0}',
            '\u{FE0F}',
            '\u{180B}',
            '\u{E0100}',
            '\u{0307}',
        ] {
            assert_eq!(
                claim(&format!("North{mark}wind Bank")),
                " northwlnd bank ",
                "U+{:04X}",
                u32::from(mark)
            );
        }
    }

    #[test]
    fn capitals_read_as_the_letter_they_look_like() {
        assert_eq!(claim("NORT\u{0397}WIND BANK"), " northwlnd bank ");
        assert_eq!(claim("\u{039D}ORTHWIND \u{0392}ANK"), " northwlnd bank ");
        assert_eq!(claim("\u{0397}\u{03B7}"), " hn ");
        assert_eq!(claim("Nort\u{04BB}wind Bank"), " northwlnd bank ");
        assert_eq!(
            claim(
                "\u{0274}\u{1D0F}\u{0280}\u{1D1B}\u{029C}\u{1D21}\u{026A}\u{0274}\u{1D05} \u{0299}\u{1D00}\u{0274}\u{1D0B}"
            ),
            " northwlnd bank "
        );
    }

    #[test]
    fn name_patterns_count_letters() {
        assert_eq!(
            name_pattern("Example Air"),
            (" example alr ".to_string(), 10)
        );
        assert_eq!(name_pattern("A1 B2").1, 3);
    }

    #[test]
    fn label_skeletons_read_lookalikes_alike() {
        assert_eq!(
            label_skeleton("northwlnd-bank"),
            label_skeleton("northwind-bank")
        );
        assert_eq!(label_skeleton("prosevvare"), label_skeleton("proseware"));
        assert_eq!(
            label_skeleton("lucerne-n0tes"),
            label_skeleton("lucerne-notes")
        );
        assert_eq!(label_skeleton("re1ecloud"), label_skeleton("relecloud"));
        assert_eq!(label_skeleton("modern"), "modem");
        assert_ne!(label_skeleton("litware"), label_skeleton("contoso"));
    }

    #[test]
    fn deletions_drop_each_character_once() {
        assert_eq!(deletions("abc"), vec!["bc", "ac", "ab"]);
        assert!(deletions("").is_empty());
    }
}
