//! Invented brands, people and mailbox domains. Every domain is under `.example`, `.test`,
//! `example.com`, `example.org` or `example.net`.

/// An invented organization that sends mail.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Brand {
    /// The name in Latin script.
    pub name: &'static str,
    /// The name as Russian mail writes it.
    pub name_ru: &'static str,
    /// The registrable domain.
    pub domain: &'static str,
    /// Two capital letters for references.
    pub initials: &'static str,
    /// A lookalike registrable domain an attacker could own.
    pub lookalike: &'static str,
    /// A punycode lookalike host (an A-label shape, never decoded).
    pub punycode: &'static str,
}

const fn b(
    name: &'static str,
    name_ru: &'static str,
    domain: &'static str,
    initials: &'static str,
    lookalike: &'static str,
    punycode: &'static str,
) -> Brand {
    Brand {
        name,
        name_ru,
        domain,
        initials,
        lookalike,
        punycode,
    }
}

pub(crate) const BANKS: &[Brand] = &[
    b(
        "Northwind Bank",
        "Нортвинд Банк",
        "northwind-bank.example",
        "NB",
        "northwlnd-bank.example",
        "xn--northwnd-bank-p9b.example",
    ),
    b(
        "Woodgrove Bank",
        "Вудгроув Банк",
        "woodgrove-bank.test",
        "WB",
        "woodgrove-bank-secure.test",
        "xn--wodgrove-bank-1kc.test",
    ),
    b(
        "Coho Savings",
        "Кохо Сбережения",
        "coho-savings.example",
        "CS",
        "coho-savlngs.example",
        "xn--coho-savngs-7xb.example",
    ),
];

pub(crate) const SERVICES: &[Brand] = &[
    b(
        "Litware",
        "Литвер",
        "litware.example",
        "LW",
        "litware-login.example",
        "xn--litwre-3ya.example",
    ),
    b(
        "Trey Research Cloud",
        "Трей Рисерч Клауд",
        "treyresearch.test",
        "TR",
        "trey-research.test",
        "xn--treyresarch-8jb.test",
    ),
    b(
        "Proseware",
        "Просвер",
        "proseware.example",
        "PW",
        "prosevvare.example",
        "xn--prosewre-5ya.example",
    ),
    b(
        "Relecloud",
        "Релеклауд",
        "relecloud.example",
        "RC",
        "re1ecloud.example",
        "xn--relcloud-9ya.example",
    ),
    b(
        "Lucerne Notes",
        "Люцерн Заметки",
        "lucerne-notes.test",
        "LN",
        "lucerne-n0tes.test",
        "xn--lucerne-ntes-4kc.test",
    ),
];

pub(crate) const SHOPS: &[Brand] = &[
    b(
        "Fabrikam Shop",
        "Магазин Фабрикам",
        "fabrikam-shop.example",
        "FS",
        "fabrikam-shop-sale.example",
        "xn--fabrkam-shop-3ib.example",
    ),
    b(
        "Wingtip Toys",
        "Вингтип Тойз",
        "wingtip-toys.test",
        "WT",
        "wingtlp-toys.test",
        "xn--wingtp-toys-6ib.test",
    ),
    b(
        "Wide World Importers",
        "Уайд Уорлд Импортерс",
        "wideworld.example",
        "WW",
        "wideworld-orders.example",
        "xn--wideworl-5ya.example",
    ),
    b(
        "Alpine Ski House",
        "Альпайн Ски Хаус",
        "alpine-ski.test",
        "AS",
        "alpine-skl.test",
        "xn--alpne-ski-8ib.test",
    ),
    b(
        "Fourth Coffee",
        "Форс Кофе",
        "fourth-coffee.example",
        "FC",
        "fourth-cofee.example",
        "xn--furth-coffee-5ib.example",
    ),
];

pub(crate) const CARRIERS: &[Brand] = &[
    b(
        "Contoso Parcels",
        "Контосо Посылки",
        "contoso-parcels.example",
        "CP",
        "contoso-parce1s.example",
        "xn--contso-parcels-1kc.example",
    ),
    b(
        "Adventure Works Delivery",
        "Адвенчер Воркс Доставка",
        "adventure-delivery.test",
        "AW",
        "adventure-de1ivery.test",
        "xn--adventre-delivery-6kc.test",
    ),
];

pub(crate) const AIRLINES: &[Brand] = &[
    b(
        "Example Air",
        "Экзампл Эйр",
        "example-air.example",
        "EA",
        "example-alr.example",
        "xn--exmple-air-9ya.example",
    ),
    b(
        "Blue Yonder Airlines",
        "Блю Йондер Эйрлайнс",
        "blue-yonder.test",
        "BY",
        "blue-yonder-checkin.test",
        "xn--blue-yonde-7kc.test",
    ),
];

pub(crate) const HOTELS: &[Brand] = &[
    b(
        "Tailspin Hotels",
        "Отели Тейлспин",
        "tailspin-hotels.example",
        "TH",
        "tailspin-hote1s.example",
        "xn--tailspn-hotels-6ib.example",
    ),
    b(
        "Margie's Travel",
        "Марджис Тревел",
        "margies-travel.test",
        "MT",
        "margies-trave1.test",
        "xn--margis-travel-8jb.test",
    ),
];

pub(crate) const BILLERS: &[Brand] = &[
    b(
        "VanArsdel Telecom",
        "ВанАрсдел Телеком",
        "vanarsdel.example",
        "VT",
        "vanarsde1.example",
        "xn--vanarsdl-5ya.example",
    ),
    b(
        "Humongous Insurance",
        "Хьюмонгус Страхование",
        "humongous-insurance.test",
        "HI",
        "humongous-lnsurance.test",
        "xn--humongus-insurance-6kc.test",
    ),
    b(
        "City Power Example",
        "Горэнерго Пример",
        "citypower.example",
        "CE",
        "citypovver.example",
        "xn--citypowr-5ya.example",
    ),
];

pub(crate) const PUBLISHERS: &[Brand] = &[
    b(
        "Lucerne Publishing",
        "Издательство Люцерн",
        "lucerne-publishing.example",
        "LP",
        "lucerne-pub.example",
        "xn--lucerne-publshing-8jb.example",
    ),
    b(
        "Graphic Design Institute",
        "Институт графического дизайна",
        "graphic-design.test",
        "GD",
        "graphic-deslgn.test",
        "xn--graphc-design-6ib.test",
    ),
    b(
        "Southridge Video",
        "Саутридж Видео",
        "southridge-video.example",
        "SV",
        "southrldge-video.example",
        "xn--southrdge-video-8jb.example",
    ),
];

/// The brands table of the invented world, in the `bento-brands/1` format of
/// `bento-brands`: every brand above with its Latin and Russian names and its own
/// registrable domain, never its lookalike or punycode domain. Deterministic.
pub(crate) fn table() -> String {
    let mut out = String::from(
        "# The brands of bento's invented corpus world, generated from apps/bento-corpus.\n\
         format = \"bento-brands/1\"\n",
    );
    for brand in [
        BANKS, SERVICES, SHOPS, CARRIERS, AIRLINES, HOTELS, BILLERS, PUBLISHERS,
    ]
    .into_iter()
    .flatten()
    {
        let id: String = brand
            .name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect();
        out.push_str(&format!(
            "\n[[brand]]\nid = \"{id}\"\nnames = [\"{}\", \"{}\"]\ndomains = [\"{}\"]\n",
            quote(brand.name),
            quote(brand.name_ru),
            brand.domain
        ));
    }
    out
}

fn quote(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// An invented person.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Person {
    pub first: &'static str,
    pub full: &'static str,
    pub local: &'static str,
}

const fn p(first: &'static str, full: &'static str, local: &'static str) -> Person {
    Person { first, full, local }
}

pub(crate) const PEOPLE_EN: &[Person] = &[
    p("Ada", "Ada Example", "ada"),
    p("Sam", "Sam Sample", "sam.sample"),
    p("Robin", "Robin Tester", "robin.t"),
    p("Alex", "Alex Demo", "alex.demo"),
    p("Jordan", "Jordan Placeholder", "jordan.p"),
    p("Casey", "Casey Mockford", "casey"),
    p("Morgan", "Morgan Fixture", "morgan.f"),
    p("Taylor", "Taylor Stub", "taylor.stub"),
];

pub(crate) const PEOPLE_RU: &[Person] = &[
    p("Анна", "Анна Пример", "anna.primer"),
    p("Иван", "Иван Образцов", "ivan.obraztsov"),
    p("Мария", "Мария Тестова", "maria.testova"),
    p("Пётр", "Пётр Демонстров", "petr.demo"),
    p("Ольга", "Ольга Шаблонова", "olga.sh"),
    p("Сергей", "Сергей Макетов", "sergey.maketov"),
    p("Елена", "Елена Заглушкина", "elena.z"),
    p("Дмитрий", "Дмитрий Пробный", "dmitry.p"),
];

/// Mailbox provider domains for people.
pub(crate) const MAILBOXES: &[&str] = &[
    "example.org",
    "example.net",
    "litware-mail.example",
    "post.test",
    "mail.example.com",
];

/// Discussion lists.
pub(crate) const LISTS: &[(&str, &str, &str)] = &[
    ("astronomy-club", "Astronomy Club", "lists.example.org"),
    ("rust-learners", "Rust Learners", "lists.example.net"),
    ("garden-share", "Garden Share", "groups.post.test"),
    ("photo-walks", "Photo Walks", "lists.example.org"),
];

/// The registrable domain of `host`: its last two labels (no multi-label suffix is used here).
pub(crate) fn registrable(host: &str) -> String {
    let labels: Vec<&str> = host.rsplitn(3, '.').collect();
    match labels.as_slice() {
        [tld, sld, ..] => format!("{sld}.{tld}"),
        _ => host.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bento_input::is_valid_domain;

    fn all() -> impl Iterator<Item = &'static Brand> {
        [
            BANKS, SERVICES, SHOPS, CARRIERS, AIRLINES, HOTELS, BILLERS, PUBLISHERS,
        ]
        .into_iter()
        .flatten()
    }

    fn reserved(d: &str) -> bool {
        d.ends_with(".example")
            || d.ends_with(".test")
            || ["example.com", "example.org", "example.net"]
                .iter()
                .any(|r| d == *r || d.ends_with(&format!(".{r}")))
    }

    #[test]
    fn every_domain_is_reserved_and_valid() {
        for brand in all() {
            for d in [brand.domain, brand.lookalike, brand.punycode] {
                assert!(is_valid_domain(d), "{}", brand.initials);
                assert!(reserved(d), "{}", brand.initials);
            }
            assert_ne!(registrable(brand.lookalike), brand.domain);
            assert!(brand.punycode.starts_with("xn--"));
        }
        for d in MAILBOXES {
            assert!(is_valid_domain(d) && reserved(d));
        }
        for (_, _, d) in LISTS {
            assert!(is_valid_domain(d) && reserved(d));
        }
    }

    #[test]
    fn the_brands_table_names_every_brand_with_its_own_domain() {
        let table = table();
        for brand in all() {
            assert!(table.contains(&format!("domains = [\"{}\"]", brand.domain)));
            assert!(!table.contains(brand.lookalike), "{}", brand.initials);
            assert!(!table.contains(brand.punycode), "{}", brand.initials);
        }
        assert_eq!(table, super::table());
    }

    #[test]
    fn registrable_takes_two_labels() {
        assert_eq!(
            registrable("mail.northwind-bank.example"),
            "northwind-bank.example"
        );
        assert_eq!(registrable("example.com"), "example.com");
        assert_eq!(registrable("a.b.example.com"), "example.com");
    }
}
