use super::*;

fn obs(address: &str, name: &str, aligned: u32) -> Observation {
    Observation {
        address: address.into(),
        names: vec![NameCount {
            name: name.into(),
            count: aligned.max(1),
        }],
        aligned,
        ..Default::default()
    }
}

fn run(o: &[Observation]) -> Vec<Candidate> {
    candidates(o, &[], &[], &[], &Brands::empty())
}

#[test]
fn tiers() {
    assert_eq!(tier(&obs("a@example.com", "A B", 3)), Tier::Aligned);
    assert_eq!(tier(&obs("a@example.com", "A B", 0)), Tier::Untrusted);
    let mut o = obs("a@example.com", "A B", 0);
    o.on_card = true;
    assert_eq!(tier(&o), Tier::Own);
    o.unaligned = 1;
    assert_eq!(tier(&o), Tier::Untrusted);
}

#[test]
fn one_person_across_domains_and_scripts() {
    let c = run(&[
        obs("anna@example.com", "Anna Petrova", 3),
        obs("a.petrova@example.org", "Анна Петрова", 2),
        obs("max@example.net", "Max Mustermann", 4),
    ]);
    assert_eq!(c.len(), 1);
    let c = &c[0];
    assert_eq!(c.addresses, ["a.petrova@example.org", "anna@example.com"]);
    assert_eq!(c.names, ["Anna Petrova", "Анна Петрова"]);
    assert_eq!(
        c.links[0].reasons,
        [Reason::SameName, Reason::LocalPartsMatchName]
    );
    assert_eq!(c.confidence, Confidence::Possible);
    assert_eq!(
        c.joins,
        [PeopleOverride::Join {
            a: "email:a.petrova@example.org".into(),
            b: "email:anna@example.com".into(),
        }]
    );
    assert_eq!(c.key.len(), 16);
}

#[test]
fn same_domain_with_matching_local_parts_is_likely() {
    let c = run(&[
        obs("anna@example.com", "Anna Petrova", 3),
        obs("anna.petrova@example.com", "Petrova Anna", 1),
    ]);
    assert_eq!(c[0].confidence, Confidence::Likely);
    assert_eq!(
        c[0].links[0].reasons,
        [
            Reason::SameName,
            Reason::LocalPartsMatchName,
            Reason::SameDomain
        ]
    );
}

#[test]
fn input_order_does_not_matter() {
    let mut o = vec![
        obs("anna@example.com", "Anna Petrova", 3),
        obs("a.petrova@example.org", "Анна Петрова", 2),
        obs("anna.p@example.net", "Anna Petrova", 1),
    ];
    let a = run(&o);
    o.reverse();
    assert_eq!(run(&o), a);
    assert_eq!(a[0].addresses.len(), 3);
    assert_eq!(a[0].links.len(), 2);
}

#[test]
fn shared_names() {
    assert!(is_shared_local("Info"));
    assert!(is_shared_local("support+eu"));
    assert!(!is_shared_local("anna"));
    assert_eq!(Reason::ReplyTo.name(), "reply_to");
    assert_eq!(version(&Brands::empty()).split('+').next(), Some("1"));
}

#[test]
fn lookalike_domains() {
    assert!(lookalike("example.com", "exarnple.com"));
    assert!(lookalike("example.com", "examp1e.com"));
    assert!(lookalike("example.org", "exampel.org") || near("example.org", "exampe.org"));
    assert!(!lookalike("example.com", "example.com"));
    assert!(!lookalike("example.com", "contoso.net"));
}
