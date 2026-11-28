use super::*;

#[test]
fn version_names_algorithm_table_and_brands() {
    let p = Planner::new().unwrap();
    let v = p.version();
    assert!(v.starts_with("1+"));
    assert_eq!(v.split('+').nth(1).map(str::len), Some(12));
    assert_eq!(
        p.clone().with_brands(Arc::new(Brands::empty())).version(),
        v
    );
}

#[test]
fn names_are_stable() {
    assert_eq!(Withheld::Impersonation.name(), "impersonation");
    assert_eq!(Warning::ZoneNotIana.name(), "zone_not_iana");
    assert_eq!(
        serde_json::to_string(&Warning::OrganizerNotSender).unwrap(),
        "\"organizer_not_sender\""
    );
    assert_eq!(
        serde_json::to_string(&Zone::Offset { minutes: -330 }).unwrap(),
        "{\"type\":\"offset\",\"minutes\":-330}"
    );
}
