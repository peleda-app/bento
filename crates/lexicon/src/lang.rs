/// A language of the lexicon. `Any` holds phrases that are the same everywhere (symbols, ISO
/// codes, brand-neutral marks).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Lang {
    /// Language-neutral.
    Any,
    /// English.
    En,
    /// Russian.
    Ru,
    /// German.
    De,
    /// French.
    Fr,
    /// Spanish.
    Es,
    /// Portuguese.
    Pt,
    /// Italian.
    It,
    /// Dutch.
    Nl,
    /// Polish.
    Pl,
    /// Turkish.
    Tr,
    /// Ukrainian.
    Uk,
    /// Chinese.
    Zh,
    /// Japanese.
    Ja,
    /// Korean.
    Ko,
}

impl Lang {
    /// Every language in declaration order.
    pub const ALL: &'static [Self] = &[
        Self::Any,
        Self::En,
        Self::Ru,
        Self::De,
        Self::Fr,
        Self::Es,
        Self::Pt,
        Self::It,
        Self::Nl,
        Self::Pl,
        Self::Tr,
        Self::Uk,
        Self::Zh,
        Self::Ja,
        Self::Ko,
    ];

    /// Languages at full quality: their phrases may support `Verified` grades.
    pub const FULL: &'static [Self] = &[Self::En, Self::Ru];

    /// The table key: `any` or an ISO 639-1 code.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::En => "en",
            Self::Ru => "ru",
            Self::De => "de",
            Self::Fr => "fr",
            Self::Es => "es",
            Self::Pt => "pt",
            Self::It => "it",
            Self::Nl => "nl",
            Self::Pl => "pl",
            Self::Tr => "tr",
            Self::Uk => "uk",
            Self::Zh => "zh",
            Self::Ja => "ja",
            Self::Ko => "ko",
        }
    }

    /// The language with this table key.
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|l| l.code() == code)
    }

    /// The language is at full quality.
    pub fn is_full(self) -> bool {
        Self::FULL.contains(&self)
    }
}
