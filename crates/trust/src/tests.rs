use bento_insight_view::testing::{Message, MessageBuilder};
use bento_insight_view::{ArcResult, Dmarc, DmarcPolicy, ScoreBucket, SpamAction, SpamSummary};
use proptest::prelude::*;
use rinse_mail::facts::{AuthMethod, AuthOutcome};

use super::*;

fn policy() -> TrustPolicy {
    TrustPolicy::new(&["mx.example.org"], 1)
}

fn spam(dmarc: Dmarc, dkim: &[&str]) -> SpamSummary {
    SpamSummary::new(
        SpamAction::Accept,
        ScoreBucket::Ham,
        dmarc,
        dkim,
        ArcResult::None,
    )
}

fn trust_of(m: &Message) -> TrustState {
    assess(&TrustEvidence::of(&m.view()), &policy(), None)
}

#[test]
fn dmarc_pass_for_the_from_domain_aligns() {
    let m = MessageBuilder::new()
        .from(Some("Bank"), "alerts@mail.bank.example.com")
        .spam(spam(
            Dmarc::Pass {
                domain: "bank.example.com".into(),
            },
            &[],
        ))
        .build();
    assert_eq!(
        trust_of(&m),
        TrustState::Aligned {
            domain: "example.com".into()
        }
    );
}

#[test]
fn dmarc_pass_for_another_domain_is_unverified() {
    let m = MessageBuilder::new()
        .from(Some("Bank"), "alerts@bank.example.com")
        .spam(spam(
            Dmarc::Pass {
                domain: "attacker.example.org".into(),
            },
            &["attacker.example.org"],
        ))
        .build();
    assert_eq!(trust_of(&m), TrustState::Unverified);
}

#[test]
fn dmarc_fail_is_unverified_and_nothing_is_unknown() {
    let fail = MessageBuilder::new()
        .from(None, "a@example.com")
        .spam(spam(
            Dmarc::Fail {
                policy: DmarcPolicy::Reject,
            },
            &[],
        ))
        .build();
    assert_eq!(trust_of(&fail), TrustState::Unverified);
    let nothing = MessageBuilder::new().from(None, "a@example.com").build();
    assert_eq!(trust_of(&nothing), TrustState::Unknown);
}

#[test]
fn trusted_authentication_results_with_matching_signature_align() {
    let m = MessageBuilder::new()
        .from(None, "news@example.com")
        .auth_result(
            "mx.example.org",
            AuthMethod::Dkim,
            AuthOutcome::Pass,
            Some("example.com"),
        )
        .dkim_signature("example.com", false, false)
        .spam(spam(Dmarc::None, &["example.com"]))
        .build();
    assert_eq!(
        trust_of(&m),
        TrustState::Aligned {
            domain: "example.com".into()
        }
    );
}

#[test]
fn attack_lying_worker_forged_trusted_authentication_results_never_align() {
    let forged = |spam_summary: SpamSummary| {
        MessageBuilder::new()
            .from(Some("Bank"), "security@example.com")
            .auth_result(
                "mx.example.org",
                AuthMethod::Dkim,
                AuthOutcome::Pass,
                Some("example.com"),
            )
            .dkim_signature("example.com", false, false)
            .spam(spam_summary)
            .build()
    };
    let over_dmarc_fail = forged(spam(
        Dmarc::Fail {
            policy: DmarcPolicy::None,
        },
        &[],
    ));
    assert_eq!(trust_of(&over_dmarc_fail), TrustState::Unverified);
    let over_dmarc_fail_with_dkim = forged(spam(
        Dmarc::Fail {
            policy: DmarcPolicy::None,
        },
        &["example.com"],
    ));
    assert_eq!(trust_of(&over_dmarc_fail_with_dkim), TrustState::Unverified);
    let filter_saw_no_dkim_pass = forged(spam(Dmarc::None, &["example.net"]));
    assert_eq!(trust_of(&filter_saw_no_dkim_pass), TrustState::Unverified);
    let no_filter = forged(SpamSummary::not_checked());
    assert!(trust_of(&no_filter).level() <= TrustLevel::Unverified);
}

#[test]
fn attack_forged_authentication_results_from_untrusted_server_are_ignored() {
    let m = MessageBuilder::new()
        .from(Some("Bank"), "alerts@example.com")
        .auth_result(
            "mx.attacker.example.net",
            AuthMethod::Dkim,
            AuthOutcome::Pass,
            Some("example.com"),
        )
        .dkim_signature("example.com", false, false)
        .spam(spam(Dmarc::None, &["example.com"]))
        .build();
    assert_eq!(trust_of(&m), TrustState::Unverified);
}

#[test]
fn attack_trusted_id_below_the_top_field_is_ignored() {
    let m = MessageBuilder::new()
        .from(None, "alerts@example.com")
        .auth_result(
            "mx.example.org",
            AuthMethod::Dkim,
            AuthOutcome::Fail,
            Some("example.com"),
        )
        .auth_result(
            "mx.example.org",
            AuthMethod::Dkim,
            AuthOutcome::Pass,
            Some("example.com"),
        )
        .dkim_signature("example.com", false, false)
        .spam(spam(Dmarc::None, &["example.com"]))
        .build();
    assert_eq!(trust_of(&m), TrustState::Unverified);
}

#[test]
fn attack_dkim_body_length_tag_never_aligns() {
    let m = MessageBuilder::new()
        .from(None, "alerts@example.com")
        .auth_result(
            "mx.example.org",
            AuthMethod::Dkim,
            AuthOutcome::Pass,
            Some("example.com"),
        )
        .dkim_signature("example.com", false, true)
        .spam(spam(Dmarc::None, &["example.com"]))
        .build();
    assert_eq!(trust_of(&m), TrustState::Unverified);
}

#[test]
fn attack_dkim_fake_second_signature_without_l_does_not_align() {
    let m = MessageBuilder::new()
        .from(None, "alerts@example.com")
        .auth_result(
            "mx.example.org",
            AuthMethod::Dkim,
            AuthOutcome::Pass,
            Some("example.com"),
        )
        .dkim_signature("example.com", false, true)
        .dkim_signature("example.com", false, false)
        .spam(spam(Dmarc::None, &["example.com"]))
        .build();
    assert_eq!(trust_of(&m), TrustState::Unverified);
    let reversed = MessageBuilder::new()
        .from(None, "alerts@example.com")
        .auth_result(
            "mx.example.org",
            AuthMethod::Dkim,
            AuthOutcome::Pass,
            Some("example.com"),
        )
        .dkim_signature("example.com", false, false)
        .dkim_signature("example.com", false, true)
        .spam(spam(Dmarc::None, &["example.com"]))
        .build();
    assert_eq!(trust_of(&reversed), TrustState::Unverified);
}

#[test]
fn attack_unreadable_dkim_signature_does_not_align() {
    let mut m = MessageBuilder::new()
        .from(None, "alerts@example.com")
        .auth_result(
            "mx.example.org",
            AuthMethod::Dkim,
            AuthOutcome::Pass,
            Some("example.com"),
        )
        .dkim_signature("example.com", false, false)
        .spam(spam(Dmarc::None, &["example.com"]))
        .build();
    m.rendered.facts.auth.field_counts.dkim_signature += 1;
    assert_eq!(trust_of(&m), TrustState::Unverified);
    let mut capped = MessageBuilder::new()
        .from(None, "alerts@example.com")
        .auth_result(
            "mx.example.org",
            AuthMethod::Dkim,
            AuthOutcome::Pass,
            Some("example.com"),
        )
        .dkim_signature("example.com", false, false)
        .spam(spam(Dmarc::None, &["example.com"]))
        .build();
    capped.rendered.facts.auth.cap_hit = true;
    assert_eq!(trust_of(&capped), TrustState::Unverified);
}

#[test]
fn two_clean_signatures_for_the_passing_domain_align() {
    let m = MessageBuilder::new()
        .from(None, "alerts@example.com")
        .auth_result(
            "mx.example.org",
            AuthMethod::Dkim,
            AuthOutcome::Pass,
            Some("example.com"),
        )
        .dkim_signature("example.com", false, false)
        .dkim_signature("example.com", true, false)
        .spam(spam(Dmarc::None, &["example.com"]))
        .build();
    assert!(trust_of(&m).is_aligned());
}

#[test]
fn attack_pass_for_a_different_signing_domain_does_not_align() {
    let m = MessageBuilder::new()
        .from(None, "alerts@example.com")
        .auth_result(
            "mx.example.org",
            AuthMethod::Dkim,
            AuthOutcome::Pass,
            Some("example.net"),
        )
        .dkim_signature("example.net", false, false)
        .spam(spam(Dmarc::None, &["example.com"]))
        .build();
    assert_eq!(trust_of(&m), TrustState::Unverified);
}

#[test]
fn attack_missing_signature_for_the_passing_domain_does_not_align() {
    let m = MessageBuilder::new()
        .from(None, "alerts@example.com")
        .auth_result(
            "mx.example.org",
            AuthMethod::Dkim,
            AuthOutcome::Pass,
            Some("example.com"),
        )
        .dkim_signature("other.example.com", false, false)
        .spam(spam(Dmarc::None, &["example.com"]))
        .build();
    assert_eq!(trust_of(&m), TrustState::Unverified);
}

#[test]
fn attack_multiple_from_fields_never_align() {
    let m = MessageBuilder::new()
        .from(None, "alerts@example.com")
        .extra_from_field("ceo@example.com")
        .spam(spam(
            Dmarc::Pass {
                domain: "example.com".into(),
            },
            &["example.com"],
        ))
        .build();
    assert_eq!(trust_of(&m), TrustState::Unverified);
    let m = MessageBuilder::new()
        .from(None, "alerts@example.com")
        .extra_from_address("ceo@example.com")
        .spam(spam(
            Dmarc::Pass {
                domain: "example.com".into(),
            },
            &[],
        ))
        .build();
    assert_eq!(trust_of(&m), TrustState::Unverified);
    let m = MessageBuilder::new()
        .from(None, "a@example.com")
        .extra_from_field("b@example.org")
        .build();
    assert_eq!(trust_of(&m), TrustState::Unverified);
}

#[test]
fn attack_display_name_spoofing_grants_nothing() {
    let m = MessageBuilder::new()
        .from(
            Some("alerts@bank.example.com (Bank Security)"),
            "x@attacker.example.net",
        )
        .spam(spam(
            Dmarc::Pass {
                domain: "attacker.example.net".into(),
            },
            &[],
        ))
        .build();
    assert_eq!(
        trust_of(&m),
        TrustState::Aligned {
            domain: "example.net".into()
        }
    );
    assert_ne!(trust_of(&m).aligned_domain(), Some("example.com"));
}

#[test]
fn attack_lookalike_domain_aligns_only_with_itself() {
    let m = MessageBuilder::new()
        .from(None, "alerts@xn--exmple-cua.com")
        .spam(spam(
            Dmarc::Pass {
                domain: "xn--exmple-cua.com".into(),
            },
            &[],
        ))
        .build();
    assert_eq!(trust_of(&m).aligned_domain(), Some("xn--exmple-cua.com"));
}

#[test]
fn alias_hint_relays_or_unverifies() {
    let m = MessageBuilder::new()
        .from(None, "a@example.com")
        .spam(spam(
            Dmarc::Pass {
                domain: "example.com".into(),
            },
            &[],
        ))
        .build();
    let e = TrustEvidence::of(&m.view());
    let signed = AliasHint {
        provider: "relay".into(),
        signed: true,
    };
    assert_eq!(
        assess(&e, &policy(), Some(&signed)),
        TrustState::Relayed {
            provider: "relay".into()
        }
    );
    let unsigned = AliasHint {
        provider: "relay".into(),
        signed: false,
    };
    assert_eq!(
        assess(&e, &policy(), Some(&unsigned)),
        TrustState::Unverified
    );
}

#[test]
fn own_needs_alignment() {
    let m = MessageBuilder::new()
        .from(None, "me@example.org")
        .spam(spam(
            Dmarc::Pass {
                domain: "example.org".into(),
            },
            &[],
        ))
        .build();
    let view = m.view();
    let e = TrustEvidence::of(&view);
    let t = assess(&e, &policy(), None);
    assert!(is_own(&e, &t, |a| view.arrival.is_own_address(a)));
    assert!(!is_own(&e, &TrustState::Unverified, |a| view
        .arrival
        .is_own_address(a)));
}

#[test]
fn levels_order_failure_lowest() {
    assert!(TrustLevel::Unverified < TrustLevel::Unknown);
    assert!(TrustLevel::Relayed < TrustLevel::Aligned);
}

proptest! {
    #[test]
    fn never_aligned_without_a_single_from(dmarc_domain in "[a-z]{1,8}\\.example\\.com", multiple in any::<bool>()) {
        let evidence = TrustEvidence {
            from: if multiple { Some(format!("a@{dmarc_domain}")) } else { None },
            multiple_from: multiple,
            spam: spam(Dmarc::Pass { domain: dmarc_domain.clone() }, &[&dmarc_domain]),
            auth: Default::default(),
        };
        prop_assert!(!assess(&evidence, &policy(), None).is_aligned());
    }
}
