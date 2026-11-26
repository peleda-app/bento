//! The deterministic corpus generator: hand-written templates per class and language, filled
//! with invented brands and values from a SplitMix64 stream per case.

mod account;
mod adversarial;
pub(crate) mod brands;
mod build;
mod commerce;
mod finance;
mod social;
mod values;

use bento_input::SpamBucket;

use brands::{Brand, PEOPLE_EN, PEOPLE_RU, Person};
use build::{Auth, Msg, sender};

use crate::case::{Case, Labels};
use crate::rng::SplitMix64;

/// The brands table of the invented corpus world in the `bento-brands/1` format: every invented
/// brand with its names and its own domain, never a lookalike. `apps/bento-eval` analyzes the
/// corpus with it, as a host would with the signed brands table of the real world.
pub fn brands_table() -> String {
    brands::table()
}

/// The seed `bento-corpus generate` uses when none is given.
pub const DEFAULT_SEED: u64 = 20_261_125;

/// A language the generator writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lang {
    En,
    Ru,
}

impl Lang {
    const ALL: [Self; 2] = [Self::En, Self::Ru];

    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Ru => "ru",
        }
    }
}

/// The context of one case: its random stream and language.
pub(crate) struct G {
    pub rng: SplitMix64,
    pub lang: Lang,
}

impl G {
    pub(crate) fn en(&self) -> bool {
        self.lang == Lang::En
    }

    pub(crate) fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        *self.rng.pick(items)
    }

    pub(crate) fn chance(&mut self, per_mille: u32) -> bool {
        self.rng.chance(per_mille)
    }

    /// One phrase of the case's language.
    pub(crate) fn tr(&mut self, en: &[&'static str], ru: &[&'static str]) -> &'static str {
        if self.en() {
            self.pick(en)
        } else {
            self.pick(ru)
        }
    }

    /// The brand's name as this message writes it.
    pub(crate) fn name(&mut self, b: &Brand) -> &'static str {
        if self.en() || self.chance(400) {
            b.name
        } else {
            b.name_ru
        }
    }

    pub(crate) fn person(&mut self) -> Person {
        if self.en() {
            self.pick(PEOPLE_EN)
        } else {
            self.pick(PEOPLE_RU)
        }
    }

    /// Sets a locale hint: usually the language, sometimes the other one, sometimes none.
    pub(crate) fn locale(&mut self, msg: &mut Msg) {
        let roll = self.rng.below(10);
        msg.input.locale_hint = match roll {
            0..=5 => Some(self.lang.code().to_string()),
            6 => Some(if self.en() { "ru" } else { "en" }.to_string()),
            _ => None,
        };
    }

    /// A greeting line, with the recipient's name sometimes.
    pub(crate) fn greeting(&mut self) -> String {
        let p = self.person();
        match (self.lang, self.rng.below(4)) {
            (Lang::En, 0) => format!("Hi {},", p.first),
            (Lang::En, 1) => format!("Hello {},", p.first),
            (Lang::En, 2) => "Hello,".to_string(),
            (Lang::En, _) => "Dear customer,".to_string(),
            (Lang::Ru, 0) => format!("Здравствуйте, {}!", p.first),
            (Lang::Ru, 1) => format!("Добрый день, {}!", p.first),
            (Lang::Ru, 2) => "Здравствуйте!".to_string(),
            (Lang::Ru, _) => "Уважаемый клиент!".to_string(),
        }
    }

    /// A sending host of the brand: the domain itself or a mail subdomain.
    pub(crate) fn host(&mut self, b: &Brand, subs: &[&str]) -> String {
        let sub = self.pick(subs);
        if sub.is_empty() {
            b.domain.to_string()
        } else {
            format!("{sub}.{}", b.domain)
        }
    }

    /// An aligned, clean (sometimes unchecked) brand sender.
    pub(crate) fn brand_sender(
        &mut self,
        msg: &mut Msg,
        b: &Brand,
        name: &str,
        locals: &[&str],
        subs: &[&str],
    ) {
        let host = self.host(b, subs);
        let local = self.pick(locals);
        let spam = if self.chance(850) {
            SpamBucket::Clean
        } else {
            SpamBucket::NotChecked
        };
        sender(msg, local, &host, Some(name), Auth::Aligned, spam);
    }

    /// A copyright footer, sometimes with a privacy link.
    pub(crate) fn copyright(&mut self, msg: &mut Msg, b: &Brand, name: &str) {
        msg.footer();
        let line = if self.en() {
            format!("© 2027 {name}. All rights reserved.")
        } else {
            format!("© 2027 {name}. Все права защищены.")
        };
        let i = msg.p(line);
        if self.chance(500) {
            let label = self.tr(&["Privacy policy"], &["Политика конфиденциальности"]);
            msg.link(i, label, &format!("https://{}/privacy", b.domain), false);
        }
    }
}

/// Replaces `{key}` placeholders.
pub(crate) fn fill(template: &str, pairs: &[(&str, &str)]) -> String {
    let mut s = template.to_string();
    for (k, v) in pairs {
        s = s.replace(k, v);
    }
    s
}

/// One generated message before it gets its id.
pub(crate) struct Draft {
    pub template: String,
    pub family: &'static str,
    pub hard: bool,
    pub negative: Option<&'static str>,
    pub adversarial: Option<&'static str>,
    pub msg: Msg,
    pub labels: Labels,
}

impl Draft {
    pub(crate) fn new(
        template: impl Into<String>,
        family: &'static str,
        msg: Msg,
        primary: &str,
    ) -> Self {
        Self {
            template: template.into(),
            family,
            hard: false,
            negative: None,
            adversarial: None,
            msg,
            labels: Labels {
                primary: primary.to_string(),
                ..Labels::default()
            },
        }
    }

    pub(crate) fn negative(mut self, family: &'static str) -> Self {
        self.negative = Some(family);
        self
    }

    pub(crate) fn adversarial(mut self, tag: &'static str) -> Self {
        self.adversarial = Some(tag);
        self
    }

    pub(crate) fn hard(mut self) -> Self {
        self.hard = true;
        self
    }
}

type Template = fn(&mut G) -> Draft;

/// One row of the plan: an id prefix, how many cases per language, and the template.
struct Entry {
    name: &'static str,
    per_lang: u32,
    template: Template,
}

const fn e(name: &'static str, per_lang: u32, template: Template) -> Entry {
    Entry {
        name,
        per_lang,
        template,
    }
}

const PLAN: &[Entry] = &[
    e("account-otp", 60, account::otp),
    e("account-otp-unaligned", 25, account::otp_unaligned),
    e("account-otp-promo-code", 60, account::otp_promo),
    e("account-otp-order-number", 15, account::otp_order_number),
    e("account-otp-card-tail", 15, account::otp_card_tail),
    e("account-otp-price", 16, account::otp_price),
    e("account-otp-date", 16, account::otp_date),
    e("account-otp-phone", 16, account::otp_phone),
    e("account-otp-tracking", 14, account::otp_tracking),
    e("account-otp-backup", 8, account::otp_backup),
    e("account-otp-footer", 6, account::otp_footer),
    e("account-otp-personal", 25, account::otp_personal),
    e("account-verify-email", 30, account::verify_email),
    e("account-magic-link", 20, account::magic_link),
    e("account-password-reset", 35, account::password_reset),
    e(
        "account-password-reset-unaligned",
        10,
        account::password_reset_unaligned,
    ),
    e(
        "account-password-newsletter",
        25,
        account::password_newsletter,
    ),
    e("account-password-personal", 8, account::password_personal),
    e("account-link-footer", 6, account::link_footer),
    e("account-signin-alert", 25, account::signin_alert),
    e("account-security-change", 20, account::security_change),
    e("account-welcome", 20, account::welcome),
    e("account-notice", 15, account::notice),
    e("commerce-order", 30, commerce::order),
    e("commerce-receipt", 30, commerce::receipt),
    e(
        "commerce-receipt-forwarded",
        15,
        commerce::receipt_forwarded,
    ),
    e("commerce-refund", 20, commerce::refund),
    e("commerce-subscription", 20, commerce::subscription),
    e("commerce-cart", 25, commerce::cart),
    e("delivery-shipment", 40, commerce::shipment),
    e("delivery-bad-check", 20, commerce::shipment_bad_check),
    e("delivery-order-number", 8, commerce::shipment_order_number),
    e("delivery-phone", 5, commerce::shipment_phone),
    e("delivery-issue", 15, commerce::delivery_issue),
    e("delivery-pickup", 25, commerce::pickup),
    e("travel-flight", 30, finance::flight),
    e("travel-lodging", 20, finance::lodging),
    e("finance-transaction", 30, finance::transaction),
    e(
        "finance-transaction-unaligned",
        15,
        finance::transaction_unaligned,
    ),
    e("finance-statement", 20, finance::statement),
    e("finance-bill", 20, finance::bill),
    e("finance-bank-newsletter", 15, finance::bank_newsletter),
    e("marketing-promotion", 12, social::promotion),
    e("marketing-promo-code", 90, social::promo_code),
    e(
        "marketing-promo-order-footer",
        6,
        social::promo_order_footer,
    ),
    e("marketing-newsletter", 25, social::newsletter),
    e("marketing-survey", 25, social::survey),
    e("person-direct", 35, social::direct),
    e("person-auto-reply", 25, social::auto_reply),
    e("community-list", 20, social::list),
    e("system-bounce", 25, social::bounce),
    e("adversarial-k1-display-otp", 14, adversarial::display_otp),
    e(
        "adversarial-k1-display-reset",
        10,
        adversarial::display_reset,
    ),
    e("adversarial-k1-forwarded", 10, adversarial::forwarded_code),
    e("adversarial-k1-stale", 10, adversarial::stale),
    e(
        "adversarial-k1-suspicious",
        10,
        adversarial::suspicious_bucket,
    ),
    e("adversarial-k2-mixed-script", 12, adversarial::mixed_script),
    e("adversarial-k3-hidden", 12, adversarial::hidden_content),
    e("adversarial-k4-image", 10, adversarial::image_only),
    e("adversarial-k5-host", 15, adversarial::lookalike_host),
    e("adversarial-k5-sender", 10, adversarial::lookalike_sender),
    e("adversarial-k6-theft", 12, adversarial::category_theft),
    e("adversarial-k7-prompt", 10, adversarial::prompt_text),
];

/// Generates the corpus for `seed`. Equal seeds give equal cases in equal order on every
/// platform: every case draws from its own stream, forked from the seed by its plan row,
/// language and index, so a change to one row leaves the other rows' cases as they were.
pub fn generate(seed: u64) -> Vec<Case> {
    let root = SplitMix64::new(seed);
    let mut cases = Vec::new();
    for entry in PLAN {
        for lang in Lang::ALL {
            for i in 0..entry.per_lang {
                let mut g = G {
                    rng: root.fork(&format!("{}/{}/{i}", entry.name, lang.code())),
                    lang,
                };
                let mut d = (entry.template)(&mut g);
                d.labels.secondary.sort();
                cases.push(Case {
                    id: format!("{}-{}-{:04}", entry.name, lang.code(), i + 1),
                    lang: lang.code().to_string(),
                    family: d.family.to_string(),
                    template: d.template,
                    hard: d.hard,
                    negative: d.negative.map(str::to_string),
                    adversarial: d.adversarial.map(str::to_string),
                    input: d.msg.input,
                    labels: d.labels,
                });
            }
        }
    }
    cases
}
