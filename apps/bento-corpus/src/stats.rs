use std::collections::BTreeMap;
use std::fmt;

use crate::case::Case;

/// Counts over a set of cases. Holds ids of classes, languages and families only, never
/// message content.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stats {
    /// All cases.
    pub total: usize,
    /// Cases with a negative family.
    pub negatives: usize,
    /// Cases with an adversarial tag.
    pub adversarial: usize,
    /// Cases from a template marked hard.
    pub hard: usize,
    /// Cases per primary class.
    pub by_class: BTreeMap<String, usize>,
    /// Cases per primary class and language.
    pub by_class_lang: BTreeMap<(String, String), usize>,
    /// Cases per language.
    pub by_lang: BTreeMap<String, usize>,
    /// Cases per negative family.
    pub by_negative: BTreeMap<String, usize>,
    /// Cases per adversarial tag.
    pub by_adversarial: BTreeMap<String, usize>,
}

impl Stats {
    /// The share of cases with a negative family, 0 for an empty set.
    pub fn negative_share(&self) -> f64 {
        if self.total == 0 {
            return 0.0;
        }
        self.negatives as f64 / self.total as f64
    }
}

/// Counts `cases`.
pub fn stats(cases: &[Case]) -> Stats {
    let mut s = Stats {
        total: cases.len(),
        ..Stats::default()
    };
    for c in cases {
        *s.by_class.entry(c.labels.primary.clone()).or_default() += 1;
        *s.by_class_lang
            .entry((c.labels.primary.clone(), c.lang.clone()))
            .or_default() += 1;
        *s.by_lang.entry(c.lang.clone()).or_default() += 1;
        if let Some(n) = &c.negative {
            s.negatives += 1;
            *s.by_negative.entry(n.clone()).or_default() += 1;
        }
        if let Some(a) = &c.adversarial {
            s.adversarial += 1;
            *s.by_adversarial.entry(a.clone()).or_default() += 1;
        }
        if c.hard {
            s.hard += 1;
        }
    }
    s
}

fn section(f: &mut fmt::Formatter<'_>, title: &str, map: &BTreeMap<String, usize>) -> fmt::Result {
    writeln!(f, "{title}:")?;
    for (k, v) in map {
        writeln!(f, "  {k:<32} {v:>6}")?;
    }
    Ok(())
}

impl fmt::Display for Stats {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "cases {}, hard negatives {} ({:.1}%), adversarial {}, hard templates {}",
            self.total,
            self.negatives,
            self.negative_share() * 100.0,
            self.adversarial,
            self.hard
        )?;
        section(f, "per language", &self.by_lang)?;
        writeln!(f, "per class (total, then per language):")?;
        let langs: Vec<&String> = self.by_lang.keys().collect();
        for (class, n) in &self.by_class {
            write!(f, "  {class:<32} {n:>6}")?;
            for l in &langs {
                let k = self
                    .by_class_lang
                    .get(&(class.clone(), (*l).clone()))
                    .copied()
                    .unwrap_or(0);
                write!(f, "  {l} {k:>4}")?;
            }
            writeln!(f)?;
        }
        section(f, "per negative family", &self.by_negative)?;
        section(f, "per adversarial tag", &self.by_adversarial)
    }
}
