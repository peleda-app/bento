use proptest::prelude::*;

use super::*;

fn card(id: &str, name: &str, emails: &[&str], phones: &[&str]) -> Card {
    Card {
        id: id.into(),
        name: Some(name.into()),
        emails: emails.iter().map(|s| (*s).into()).collect(),
        phones: phones.iter().map(|s| (*s).into()).collect(),
        removed: false,
    }
}

fn corr(address: &str, messages: u64, from_me: u64) -> Correspondent {
    Correspondent {
        address: address.into(),
        messages,
        from_me,
    }
}

#[test]
fn cards_join_by_shared_keys() {
    let cards = [
        card("c1", "Alice", &["alice@example.com"], &["+15550100000"]),
        card(
            "c2",
            "Alice W",
            &["ALICE@work.example.org"],
            &["+15550100000"],
        ),
        card("c3", "Bob", &["bob@example.com"], &[]),
    ];
    let p = group("acc", &cards, &[], &[]);
    assert_eq!(p.persons().len(), 2);
    let alice = p.lookup("alice@work.example.org").unwrap();
    assert_eq!(alice.cards, ["c1", "c2"]);
    assert_eq!(p.lookup("Alice@Example.com").unwrap().id, alice.id);
    assert_eq!(alice.name.as_deref(), Some("Alice"));
}

#[test]
fn correspondents_need_two_messages_or_one_sent_and_never_automated() {
    let p = group(
        "acc",
        &[],
        &[
            corr("once@example.com", 1, 0),
            corr("twice@example.com", 2, 0),
            corr("wrote-to@example.com", 0, 1),
            corr("noreply@example.com", 50, 0),
            corr("bounces+1@example.com", 50, 0),
        ],
        &[],
    );
    let anchors: Vec<_> = p.persons().iter().map(|x| x.anchor.as_str()).collect();
    assert_eq!(
        anchors,
        ["email:twice@example.com", "email:wrote-to@example.com"]
    );
}

#[test]
fn never_merges_by_name() {
    let cards = [
        card("c1", "Sam", &["a@example.com"], &[]),
        card("c2", "Sam", &["b@example.com"], &[]),
    ];
    assert_eq!(group("acc", &cards, &[], &[]).persons().len(), 2);
}

#[test]
fn ids_are_stable_across_rebuilds_and_scoped() {
    let cards = [card("c1", "A", &["a@example.com"], &[])];
    let one = group("acc", &cards, &[], &[]);
    let two = group("acc", &cards, &[corr("other@example.com", 5, 0)], &[]);
    assert_eq!(
        one.lookup("a@example.com").unwrap().id,
        two.lookup("a@example.com").unwrap().id
    );
    assert_ne!(
        group("other", &cards, &[], &[]).persons()[0].id,
        one.persons()[0].id
    );
    let id = one.persons()[0].id.to_string();
    assert_eq!(id.len(), 36);
    assert_eq!(&id[14..15], "8");
}

#[test]
fn joins_and_splits_survive_rebuilds() {
    let cards = [card(
        "c1",
        "A",
        &["a@example.com", "shared@example.com"],
        &[],
    )];
    let split = [PeopleOverride::Split {
        key: "email:shared@example.com".into(),
    }];
    let p = group("acc", &cards, &[], &split);
    assert_ne!(
        p.lookup("a@example.com").unwrap().id,
        p.lookup("shared@example.com").unwrap().id
    );
    let join = [PeopleOverride::Join {
        a: "email:a@example.com".into(),
        b: "email:x@example.org".into(),
    }];
    let p = group("acc", &cards, &[corr("x@example.org", 3, 0)], &join);
    assert_eq!(
        p.lookup("a@example.com").unwrap().id,
        p.lookup("x@example.org").unwrap().id
    );
}

#[test]
fn removed_cards_and_bad_keys_are_ignored() {
    let mut c = card(
        "c1",
        "A",
        &["not an address", "a@example.com"],
        &["12345", "+1"],
    );
    let p = group("acc", std::slice::from_ref(&c), &[], &[]);
    assert_eq!(p.persons()[0].keys, ["email:a@example.com"]);
    c.removed = true;
    assert!(group("acc", &[c], &[], &[]).persons().is_empty());
}

#[test]
fn automated_prefixes() {
    assert!(is_automated_local("NoReply-billing"));
    assert!(is_automated_local("mailer-daemon"));
    assert!(!is_automated_local("norah"));
}

proptest! {
    #[test]
    fn order_does_not_matter(n in 1usize..20, seed in 0u64..1000) {
        let cards: Vec<Card> = (0..n)
            .map(|i| card(&format!("c{i}"), "N", &[&format!("u{}@example.com", (i as u64 * seed) % 7)], &[]))
            .collect();
        let mut reversed = cards.clone();
        reversed.reverse();
        prop_assert_eq!(group("s", &cards, &[], &[]), group("s", &reversed, &[], &[]));
    }
}
