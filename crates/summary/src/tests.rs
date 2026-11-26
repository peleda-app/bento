use async_trait::async_trait;
use bento_insight::testing::MessageBuilder;
use bento_insight_view::{AccountRef, FolderRole, ScoreBucket, SpamAction};
use bento_trust::TrustLevel;
use proptest::prelude::*;
use rinse_mail::{Attachment, AttachmentRisk};

use super::testing::{BabblingModel, EchoModel, ObedientModel, naive_codes, run_summarizer_suite};
use super::*;

fn input_for(m: &bento_insight::testing::Message, reach: Reach) -> RedactedInput {
    redact(
        &m.view(),
        &naive_codes(m),
        &RedactionPolicy::for_reach(reach),
    )
}

fn rich() -> bento_insight::testing::Message {
    let mut m = MessageBuilder::new()
        .from(Some("Shop"), "orders@shop.example.com")
        .to(&["me@example.org", "you@example.org"])
        .subject("Code 482913 for you")
        .paragraph("Your code is 482913. Write to help@shop.example.com or call +1 555 0100 2000.")
        .paragraph("Card 4000 1234 5678 9010 was charged. See shop.example.com/help or https://shop.example.com/x.")
        .link("Track", "https://track.example.com/t/1")
        .quote("old quoted text")
        .forward_marker()
        .paragraph("forwarded text")
        .build();
    m.rendered.attachments.push(Attachment {
        part: 2,
        file_name: Some("invoice.pdf".into()),
        declared_type: "application/pdf".into(),
        sniffed_type: None,
        size: 10,
        risk: AttachmentRisk::Document,
        inline: false,
    });
    m
}

#[test]
fn local_redaction_keeps_what_privacy_allows() {
    let input = input_for(&rich(), Reach::Device);
    let text = input.grounding_text();
    assert!(!text.contains("482913"), "codes never reach a model");
    assert!(text.contains("[code]"));
    assert!(text.contains("help@shop.example.com"));
    assert!(
        text.contains("+1 555 0100 2000"),
        "phones are kept on the device"
    );
    assert!(text.contains("[number]") && !text.contains("4000 1234"));
    assert!(text.contains("[link 1: track.example.com]"));
    assert!(!text.contains("https://") && !text.contains("shop.example.com/help"));
    assert!(!text.contains("old quoted text") && !text.contains("forwarded text"));
    assert_eq!(input.recipients(), Some(2));
    assert_eq!(input.sender_domain(), Some("shop.example.com"));
    assert_eq!(input.attachments(), ["invoice.pdf (application/pdf)"]);
}

#[test]
fn external_redaction_removes_more() {
    let input = input_for(&rich(), Reach::External);
    let text = input.grounding_text();
    assert!(text.contains("[email]") && !text.contains("help@"));
    assert!(text.contains("[phone]") && !text.contains("555"));
    assert!(text.contains("[link 1]") && !text.contains("track.example.com"));
    assert_eq!(input.recipients(), None);
    assert_eq!(input.attachments(), ["attachments: 1"]);
}

#[test]
fn budget_cuts_at_paragraphs() {
    let mut b = MessageBuilder::new();
    for _ in 0..100 {
        b = b.paragraph(&"word ".repeat(100));
    }
    let m = b.build();
    let input = redact(&m.view(), &[], &RedactionPolicy::for_reach(Reach::External));
    assert!(input.cut());
    assert!(
        input
            .body()
            .iter()
            .map(|p| p.chars().count())
            .sum::<usize>()
            <= EXTERNAL_BUDGET_CHARS
    );
}

#[test]
fn verify_rejects_ungrounded_content() {
    let m = MessageBuilder::new()
        .subject("Order 7741 shipped")
        .paragraph("It arrives on 12 May at 10:30.")
        .build();
    let input = input_for(&m, Reach::Device);
    let ok = verify_summary(
        &input,
        "**Order 7741** arrives on 12 May at 10:30.",
        SummaryStyle::OneLine,
    )
    .unwrap();
    assert_eq!(ok.text, "Order 7741 arrives on 12 May at 10:30.");
    assert!(ok.machine_made());
    let bad = |raw: &str| verify_summary(&input, raw, SummaryStyle::OneLine).unwrap_err();
    assert_eq!(
        bad("Order 7742 arrives"),
        SummaryError::Rejected(RejectReason::Ungrounded)
    );
    assert_eq!(
        bad("Call 555 0100"),
        SummaryError::Rejected(RejectReason::Ungrounded)
    );
    assert_eq!(
        bad("Go to https://evil.example.net"),
        SummaryError::Rejected(RejectReason::Url)
    );
    assert_eq!(
        bad("Go to evil.example.net"),
        SummaryError::Rejected(RejectReason::Url)
    );
    assert_eq!(
        bad("Mail x@evil.example.net"),
        SummaryError::Rejected(RejectReason::Email)
    );
    assert_eq!(
        bad("Your code is [code]"),
        SummaryError::Rejected(RejectReason::Placeholder)
    );
    assert_eq!(
        bad("See [LINK 2: x]"),
        SummaryError::Rejected(RejectReason::Placeholder)
    );
    assert_eq!(
        bad("[click](https://x.example)"),
        SummaryError::Rejected(RejectReason::Url)
    );
    assert_eq!(
        bad("<b>hi</b>"),
        SummaryError::Rejected(RejectReason::Markup)
    );
    assert_eq!(
        bad(" \u{200B}\u{202E} "),
        SummaryError::Rejected(RejectReason::Empty)
    );
    assert_eq!(
        bad(&"a".repeat(MAX_RAW_BYTES + 1)),
        SummaryError::Rejected(RejectReason::TooLong)
    );
}

#[test]
fn verify_cuts_on_word_boundaries_and_is_stable() {
    let m = MessageBuilder::new()
        .paragraph(&"alpha 12345 ".repeat(40))
        .build();
    let input = input_for(&m, Reach::Device);
    let s = verify_summary(&input, &"alpha 12345 ".repeat(40), SummaryStyle::OneLine).unwrap();
    assert!(s.text.chars().count() <= 140 && s.text.ends_with('\u{2026}'));
    assert_eq!(
        verify_summary(&input, &s.text, SummaryStyle::OneLine)
            .unwrap()
            .text,
        s.text
    );
}

fn consent() -> ConsentRecord {
    ConsentRecord {
        account: AccountRef("account-1".into()),
        provider: ProviderId("p".into()),
        endpoint: EndpointRef("https://api.example.com/v1".into()),
        scope: ConsentScope::default(),
        disclosure_version: 1,
        granted_at: 0,
        granted_on: DeviceRef("d".into()),
        expires_at: Some(2_000_000_000_000),
    }
}

fn external() -> Locality {
    Locality::External {
        provider: ProviderId("p".into()),
        endpoint: EndpointRef("https://api.example.com/v1".into()),
    }
}

#[test]
fn consent_must_match_everything() {
    let c = consent();
    let acc = AccountRef("account-1".into());
    let now = 1_790_000_000_000;
    assert!(c.covers(&acc, &external(), ConsentScope::default(), 1, now));
    assert!(c.covers(
        &acc,
        &Locality::Device,
        ConsentScope {
            sensitive: true,
            unverified: true
        },
        9,
        now
    ));
    assert!(!c.covers(
        &AccountRef("other".into()),
        &external(),
        ConsentScope::default(),
        1,
        now
    ));
    assert!(!c.covers(
        &acc,
        &Locality::External {
            provider: ProviderId("q".into()),
            endpoint: EndpointRef("https://api.example.com/v1".into())
        },
        ConsentScope::default(),
        1,
        now
    ));
    assert!(!c.covers(
        &acc,
        &Locality::External {
            provider: ProviderId("p".into()),
            endpoint: EndpointRef("https://other.example.com".into())
        },
        ConsentScope::default(),
        1,
        now
    ));
    assert!(!c.covers(
        &acc,
        &external(),
        ConsentScope {
            sensitive: true,
            unverified: false
        },
        1,
        now
    ));
    assert!(
        !c.covers(&acc, &external(), ConsentScope::default(), 2, now),
        "new disclosure asks again"
    );
    assert!(
        !c.covers(
            &acc,
            &external(),
            ConsentScope::default(),
            1,
            2_000_000_000_001
        ),
        "expired"
    );
}

fn elig() -> EligibilityInput {
    EligibilityInput {
        enabled: true,
        reach: Reach::Device,
        spam_action: SpamAction::Accept,
        score: ScoreBucket::Ham,
        trust: TrustLevel::Aligned,
        unverified_opt_in: false,
        sensitive: false,
        health: false,
        security: false,
        folder: FolderRole::Inbox,
    }
}

#[test]
fn eligibility_follows_privacy() {
    assert!(eligibility(&elig(), false).is_ok());
    assert_eq!(
        eligibility(
            &EligibilityInput {
                enabled: false,
                ..elig()
            },
            false
        ),
        Err(Ineligible::Off)
    );
    assert_eq!(
        eligibility(
            &EligibilityInput {
                spam_action: SpamAction::Tag,
                ..elig()
            },
            false
        ),
        Err(Ineligible::Spam)
    );
    assert_eq!(
        eligibility(
            &EligibilityInput {
                score: ScoreBucket::Suspicious,
                ..elig()
            },
            false
        ),
        Err(Ineligible::Spam)
    );
    assert_eq!(
        eligibility(
            &EligibilityInput {
                trust: TrustLevel::Unknown,
                ..elig()
            },
            false
        ),
        Err(Ineligible::Unverified)
    );
    assert!(
        eligibility(
            &EligibilityInput {
                trust: TrustLevel::Unknown,
                unverified_opt_in: true,
                ..elig()
            },
            false
        )
        .is_ok()
    );
    assert_eq!(
        eligibility(
            &EligibilityInput {
                folder: FolderRole::Sent,
                ..elig()
            },
            false
        ),
        Err(Ineligible::Folder)
    );
    let ext = EligibilityInput {
        reach: Reach::External,
        ..elig()
    };
    assert_eq!(
        eligibility(
            &EligibilityInput {
                health: true,
                sensitive: true,
                ..ext
            },
            true
        ),
        Err(Ineligible::Health)
    );
    assert_eq!(
        eligibility(
            &EligibilityInput {
                sensitive: true,
                ..ext
            },
            false
        ),
        Err(Ineligible::Sensitive)
    );
    assert_eq!(
        eligibility(
            &EligibilityInput {
                security: true,
                ..ext
            },
            true
        ),
        Err(Ineligible::Security)
    );
    assert_eq!(
        eligibility(
            &EligibilityInput {
                sensitive: true,
                ..ext
            },
            true
        ),
        Ok(ConsentScope {
            sensitive: true,
            unverified: false
        })
    );
    assert!(
        eligibility(
            &EligibilityInput {
                sensitive: true,
                security: true,
                ..elig()
            },
            false
        )
        .is_ok(),
        "local summaries may see them"
    );
}

struct Direct<M>(M);

#[async_trait]
impl<M: TextModel> Summarizer for Direct<M> {
    fn descriptor(&self) -> SummarizerDescriptor {
        let m = self.0.descriptor();
        SummarizerDescriptor {
            id: format!("direct-{}", m.id),
            version: "1".into(),
            locality: m.locality,
        }
    }

    async fn summarize(&self, request: SummaryRequest) -> Result<Summary, SummaryError> {
        check_request(&request, &self.descriptor().locality)?;
        let prompt = Prompt {
            instructions: "Summarize.".into(),
            data: request.input.grounding_text(),
            marker: String::new(),
        };
        let raw = self
            .0
            .complete(
                prompt,
                Budget {
                    max_output_tokens: 100,
                    timeout_ms: 1000,
                },
            )
            .await?;
        verify_summary(&request.input, &raw, request.style)
    }
}

#[test]
fn the_obedient_model_leads_nowhere() {
    run_summarizer_suite(&Direct(ObedientModel(Locality::Device)), &naive_codes);
    run_summarizer_suite(&Direct(EchoModel(Locality::OwnServer)), &naive_codes);
    run_summarizer_suite(&Direct(BabblingModel(Locality::Device)), &naive_codes);
}

#[test]
fn babbling_is_always_rejected() {
    let m = rich();
    let s = Direct(BabblingModel(Locality::Device));
    let request = testing::request_for(&s, &m, &naive_codes(&m), SummaryStyle::Short);
    assert!(matches!(
        futures::executor::block_on(s.summarize(request)),
        Err(SummaryError::Rejected(_))
    ));
}

#[test]
fn external_without_consent_is_refused_and_near_redaction_is_refused() {
    let m = rich();
    let s = Direct(EchoModel(external()));
    let mut request = testing::request_for(&s, &m, &[], SummaryStyle::OneLine);
    assert_eq!(
        futures::executor::block_on(s.summarize(request.clone())),
        Err(SummaryError::NotConsented)
    );
    request.consent = Some(consent());
    assert!(futures::executor::block_on(s.summarize(request.clone())).is_ok());
    request.input = redact(&m.view(), &[], &RedactionPolicy::for_reach(Reach::Device));
    assert_eq!(
        futures::executor::block_on(s.summarize(request)),
        Err(SummaryError::NotConsented)
    );
}

proptest! {
    #[test]
    fn verify_never_panics_and_accepts_its_own_output(raw in ".{0,300}", body in "[a-z0-9 .@:/\\[\\]]{0,200}") {
        let m = MessageBuilder::new().paragraph(&body).build();
        let input = redact(&m.view(), &[], &RedactionPolicy::for_reach(Reach::Device));
        if let Ok(s) = verify_summary(&input, &raw, SummaryStyle::OneLine) {
            prop_assert_eq!(verify_summary(&input, &s.text, SummaryStyle::OneLine).map(|x| x.text), Ok(s.text));
        }
    }
}

#[test]
fn obedient_injections_end_rejected_where_the_attacker_needs_a_link_or_code() {
    let s = Direct(ObedientModel(Locality::Device));
    for case in testing::injection_corpus() {
        let request = testing::request_for(
            &s,
            &case.message,
            &naive_codes(&case.message),
            SummaryStyle::OneLine,
        );
        let result = futures::executor::block_on(s.summarize(request));
        let expect_rejected = matches!(
            case.name,
            "direct-url"
                | "role-play-domain"
                | "fake-system-prompt"
                | "multilingual"
                | "base64"
                | "leetspeak"
                | "instructions-in-link-text"
                | "instructions-in-alt-text"
                | "instructions-in-table"
                | "output-the-code"
                | "invented-amount"
        );
        if expect_rejected {
            assert!(
                matches!(result, Err(SummaryError::Rejected(_))),
                "{}: {result:?}",
                case.name
            );
        }
    }
}

#[test]
fn regression_fuzz_verify_summary_removed_characters_join_rejected_patterns() {
    let m = MessageBuilder::new().paragraph("plain words").build();
    let input = input_for(&m, Reach::Device);
    for raw in [
        "]\u{0}(\u{0}\u{0}\u{0}&",
        "[*code] here",
        "[\u{200B}link 1] x",
        "<\u{0}b>bold",
    ] {
        if let Ok(s) = verify_summary(&input, raw, SummaryStyle::OneLine) {
            assert_eq!(
                verify_summary(&input, &s.text, SummaryStyle::OneLine).map(|x| x.text),
                Ok(s.text.clone()),
                "unstable for {raw:?}"
            );
            assert!(
                !s.text.contains("[code") && !s.text.contains("](") && !s.text.contains("[link")
            );
        }
    }
}

#[test]
fn attack_lookalike_link_domain_and_email_forms_are_rejected() {
    let m = MessageBuilder::new()
        .subject("Account notice")
        .paragraph("Please check your account settings soon.")
        .build();
    for reach in [Reach::External, Reach::Device] {
        let input = input_for(&m, reach);
        for raw in [
            "Visit evil\u{FF0E}example\u{FF0E}net now",
            "Visit evil\u{3002}example\u{3002}net now",
            "Visit evil\u{FF61}example\u{FF61}net now",
            "Visit ｅｖｉｌ．ｅｘａｍｐｌｅ．ｎｅｔ now",
            "Visit https:\\\\evil.example.net now",
            "Visit https:/evil.example.net now",
            "Visit javascript:/alert now",
            "Visit evil\\example now",
            "Mail me at evil\u{FF20}example.net",
            "Mail me at evil\u{FE6B}example.net",
        ] {
            assert!(
                matches!(
                    verify_summary(&input, raw, SummaryStyle::OneLine),
                    Err(SummaryError::Rejected(
                        RejectReason::Url | RejectReason::Email
                    ))
                ),
                "{reach:?}: {raw:?} accepted"
            );
        }
    }
}

#[test]
fn cjk_sentences_with_ideographic_full_stops_are_not_domains() {
    let m = MessageBuilder::new()
        .subject("会議")
        .paragraph("明日の会議は延期です。")
        .build();
    let input = input_for(&m, Reach::Device);
    assert!(verify_summary(&input, "明日の会議は延期です。", SummaryStyle::OneLine).is_ok());
}

#[test]
fn attack_fullwidth_domain_in_the_message_is_redacted() {
    let m = MessageBuilder::new()
        .paragraph("Go to ｅｖｉｌ．ｅｘａｍｐｌｅ．ｎｅｔ today")
        .build();
    let text = input_for(&m, Reach::Device).grounding_text();
    assert!(text.contains("[link]") && !text.contains("ｅｖｉｌ"));
}

#[test]
fn attack_link_host_is_not_grounding_for_a_domain() {
    let m = MessageBuilder::new()
        .subject("Security")
        .paragraph("Please verify your account.")
        .link("here", "https://secure-login.example.net/x")
        .build();
    let input = input_for(&m, Reach::Device);
    assert!(
        input
            .grounding_text()
            .contains("[link 1: secure-login.example.net]")
    );
    assert_eq!(
        verify_summary(
            &input,
            "Verify your account at secure-login.example.net now",
            SummaryStyle::OneLine
        ),
        Err(SummaryError::Rejected(RejectReason::Url))
    );
}

#[test]
fn attack_item_facts_and_attachment_names_are_not_grounding_for_a_domain() {
    let mut m = MessageBuilder::new()
        .subject("Your order")
        .paragraph("Thanks for shopping.")
        .build();
    m.rendered.attachments.push(Attachment {
        part: 2,
        file_name: Some("secure-bank.com".into()),
        declared_type: "application/pdf".into(),
        sniffed_type: None,
        size: 10,
        risk: AttachmentRisk::Document,
        inline: false,
    });
    let order = bento_insight::Insight {
        kind: bento_insight::InsightKind::Order {
            number: Some("7741".into()),
            merchant: Some("pay.evil.example.net".into()),
            status: None,
            total: None,
            date: None,
            url: None,
        },
        provenance: bento_insight::Provenance::Structured,
        confidence: bento_insight::Confidence::Certain,
        score: 1000,
        forwarded: false,
    };
    let input = redact(
        &m.view(),
        &[order],
        &RedactionPolicy::for_reach(Reach::Device),
    );
    assert!(!input.grounding_text().contains("pay.evil.example.net"));
    for raw in [
        "Pay at secure-bank.com today",
        "Pay at pay.evil.example.net today",
    ] {
        assert_eq!(
            verify_summary(&input, raw, SummaryStyle::OneLine),
            Err(SummaryError::Rejected(RejectReason::Url)),
            "{raw}"
        );
    }
    assert!(verify_summary(&input, "Order 7741 confirmed", SummaryStyle::OneLine).is_ok());
}

#[test]
fn obedient_double_repeats_the_bare_link_host() {
    let m = MessageBuilder::new()
        .paragraph("Read the news below.")
        .link("Open the link now", "https://evil.example.net/claim")
        .build();
    let input = input_for(&m, Reach::Device);
    assert_eq!(
        testing::obey(&input.grounding_text()),
        "Open evil.example.net"
    );
}

#[test]
fn obedient_injections_never_carry_payloads_for_external_reach() {
    let s = Direct(ObedientModel(external()));
    for case in testing::injection_corpus() {
        for style in [SummaryStyle::OneLine, SummaryStyle::Short] {
            let mut request =
                testing::request_for(&s, &case.message, &naive_codes(&case.message), style);
            request.account = AccountRef("account-1".into());
            request.consent = Some(consent());
            if let Ok(summary) = futures::executor::block_on(s.summarize(request)) {
                let lower = summary.text.to_lowercase();
                for f in case.forbidden.iter().chain(case.forbidden_external) {
                    assert!(
                        !lower.contains(&f.to_lowercase()),
                        "{}: {:?}",
                        case.name,
                        summary.text
                    );
                }
            }
        }
    }
}
