use bento_taxonomy::Taxonomy;
use proptest::prelude::*;

use crate::*;

const ALIGNED: Gates = Gates {
    aligned: true,
    impersonation: false,
};

const ALL_GATES: [Gates; 4] = [
    Gates {
        aligned: false,
        impersonation: false,
    },
    ALIGNED,
    Gates {
        aligned: false,
        impersonation: true,
    },
    Gates {
        aligned: true,
        impersonation: true,
    },
];

fn tax() -> &'static Taxonomy {
    Taxonomy::embedded().expect("embedded taxonomy")
}

fn vote(class: &str, score: u16, source: VoteSource) -> ClassVote {
    ClassVote {
        class: ClassId::new(class).expect("id"),
        score,
        source,
        reasons: Vec::new(),
    }
}

fn with(mut v: ClassVote, reasons: &[&str]) -> ClassVote {
    v.reasons = reasons.iter().map(|r| (*r).to_string()).collect();
    v
}

fn primary(votes: &[ClassVote], gates: Gates) -> ClassResult {
    combine(tax(), votes, gates).primary
}

fn summary(r: &ClassResult) -> (&str, Confidence, u16) {
    (r.class.as_str(), r.confidence, r.score)
}

#[test]
fn nothing_gives_unknown() {
    let got = combine(tax(), &[], ALIGNED);
    assert_eq!(got.primary, ClassResult::unknown());
    assert!(got.secondary.is_empty());
    assert_eq!(summary(&got.primary), ("unknown", Confidence::Possible, 0));
}

#[test]
fn thresholds() {
    let at = |score| {
        summary(&primary(
            &[vote("commerce.order", score, VoteSource::Content)],
            ALIGNED,
        ))
        .1
    };
    assert_eq!(
        primary(&[vote("commerce.order", 299, VoteSource::Content)], ALIGNED).class,
        ClassId::unknown()
    );
    assert_eq!(at(300), Confidence::Possible);
    assert_eq!(at(599), Confidence::Possible);
    assert_eq!(at(600), Confidence::Likely);
    assert_eq!(at(1000), Confidence::Likely);
}

#[test]
fn certain_needs_a_structured_vote_of_900() {
    let s = |score| {
        primary(
            &[vote("travel.flight", score, VoteSource::Structured)],
            ALIGNED,
        )
    };
    assert_eq!(
        summary(&s(900)),
        ("travel.flight", Confidence::Certain, 900)
    );
    assert_eq!(s(899).confidence, Confidence::Likely);
    let supported = primary(
        &[
            vote("travel.flight", 850, VoteSource::Structured),
            vote("travel.flight", 1000, VoteSource::Content),
        ],
        ALIGNED,
    );
    assert_eq!(
        summary(&supported),
        ("travel.flight", Confidence::Likely, 1000)
    );
    let content = primary(&[vote("travel.flight", 1000, VoteSource::Content)], ALIGNED);
    assert_eq!(content.confidence, Confidence::Likely);
}

#[test]
fn the_best_vote_sets_the_base_and_others_add_bounded_support() {
    let p = |votes: &[ClassVote]| primary(votes, ALIGNED).score;
    assert_eq!(p(&[vote("commerce.order", 500, VoteSource::Content)]), 500);
    assert_eq!(
        p(&[
            vote("commerce.order", 500, VoteSource::Content),
            vote("commerce.order", 400, VoteSource::Headers)
        ]),
        600
    );
    assert_eq!(
        p(&[
            vote("commerce.order", 400, VoteSource::Headers),
            vote("commerce.order", 500, VoteSource::Content)
        ]),
        600
    );
    assert_eq!(
        p(&[
            vote("commerce.order", 800, VoteSource::Content),
            vote("commerce.order", 800, VoteSource::Domain)
        ]),
        950
    );
    assert_eq!(
        p(&[
            vote("commerce.order", 700, VoteSource::Content),
            vote("commerce.order", 700, VoteSource::Content),
            vote("commerce.order", 700, VoteSource::Content)
        ]),
        1000
    );
    assert_eq!(
        p(&[
            vote("commerce.order", 250, VoteSource::Content),
            vote("commerce.order", 250, VoteSource::Domain)
        ]),
        312
    );
}

#[test]
fn scores_above_the_cap_count_as_the_cap() {
    let got = primary(
        &[vote("travel.flight", u16::MAX, VoteSource::Structured)],
        ALIGNED,
    );
    assert_eq!(summary(&got), ("travel.flight", Confidence::Certain, 1000));
}

#[test]
fn ties_break_by_family_order_then_code() {
    let tie = |a: &str, b: &str| {
        primary(
            &[
                vote(a, 700, VoteSource::Content),
                vote(b, 700, VoteSource::Content),
            ],
            ALIGNED,
        )
        .class
        .to_string()
    };
    assert_eq!(
        tie("marketing.promotion", "account.welcome"),
        "account.welcome"
    );
    assert_eq!(
        tie("commerce.order", "delivery.shipment"),
        "delivery.shipment"
    );
    assert_eq!(
        tie("person.direct", "marketing.newsletter"),
        "person.direct"
    );
    assert_eq!(tie("commerce.receipt", "commerce.order"), "commerce.order");
    assert_eq!(tie("commerce.order", "commerce.receipt"), "commerce.order");
}

#[test]
fn a_higher_score_beats_family_order() {
    let got = primary(
        &[
            vote("account.welcome", 650, VoteSource::Content),
            vote("marketing.promotion", 700, VoteSource::Content),
        ],
        ALIGNED,
    );
    assert_eq!(got.class.as_str(), "marketing.promotion");
}

#[test]
fn secondaries_are_the_next_three_above_possible() {
    let votes = [
        vote("marketing.promotion", 400, VoteSource::Content),
        vote("commerce.order", 900, VoteSource::Content),
        vote("delivery.shipment", 500, VoteSource::Content),
        vote("travel.flight", 350, VoteSource::Content),
        vote("events.ticket", 320, VoteSource::Content),
        vote("social.digest", 299, VoteSource::Content),
    ];
    let got = combine(tax(), &votes, ALIGNED);
    assert_eq!(got.primary.class.as_str(), "commerce.order");
    let rest: Vec<&str> = got.secondary.iter().map(|r| r.class.as_str()).collect();
    assert_eq!(
        rest,
        ["delivery.shipment", "marketing.promotion", "travel.flight"]
    );
}

#[test]
fn model_votes_alone_give_nothing() {
    let got = combine(
        tax(),
        &[vote("commerce.order", 1000, VoteSource::Model)],
        ALIGNED,
    );
    assert_eq!(got.primary, ClassResult::unknown());
}

#[test]
fn model_votes_need_a_rule_vote_at_the_floor() {
    let below = primary(
        &[
            vote("commerce.order", 299, VoteSource::Content),
            vote("commerce.order", 1000, VoteSource::Model),
        ],
        ALIGNED,
    );
    assert_eq!(below.class, ClassId::unknown());
    let at = primary(
        &[
            vote("commerce.order", 300, VoteSource::Content),
            vote("commerce.order", 1000, VoteSource::Model),
        ],
        ALIGNED,
    );
    assert_eq!(summary(&at), ("commerce.order", Confidence::Possible, 400));
    let supported_to_floor = primary(
        &[
            vote("commerce.order", 250, VoteSource::Content),
            vote("commerce.order", 250, VoteSource::Domain),
            vote("commerce.order", 1000, VoteSource::Model),
        ],
        ALIGNED,
    );
    assert_eq!(supported_to_floor.score, 312);
}

#[test]
fn model_votes_add_at_most_the_cap() {
    let votes = [
        vote("commerce.order", 550, VoteSource::Content),
        vote("commerce.order", 1000, VoteSource::Model),
        vote("commerce.order", 1000, VoteSource::Model),
        vote("commerce.order", 900, VoteSource::Model),
    ];
    assert_eq!(
        summary(&primary(&votes, ALIGNED)),
        ("commerce.order", Confidence::Likely, 650)
    );
    let small = [
        vote("commerce.order", 550, VoteSource::Content),
        vote("commerce.order", 400, VoteSource::Model),
    ];
    assert_eq!(primary(&small, ALIGNED).score, 590);
}

#[test]
fn model_votes_never_make_a_class_certain() {
    let votes = [
        vote("travel.flight", 850, VoteSource::Structured),
        vote("travel.flight", 1000, VoteSource::Model),
    ];
    assert_eq!(
        summary(&primary(&votes, ALIGNED)),
        ("travel.flight", Confidence::Likely, 950)
    );
}

#[test]
fn model_votes_never_touch_sensitive_or_account_classes() {
    for class in [
        "finance.bill",
        "account.otp",
        "account.welcome",
        "health.appointment",
        "government.notice",
    ] {
        let votes = [
            with(vote(class, 550, VoteSource::Content), &["rule"]),
            with(vote(class, 1000, VoteSource::Model), &["model_says"]),
        ];
        let got = primary(&votes, ALIGNED);
        assert_eq!(got.score, 550, "{class}");
        assert_eq!(got.confidence, Confidence::Possible, "{class}");
        assert_eq!(got.reasons, ["rule"], "{class}");
    }
}

#[test]
fn model_votes_may_reorder_proposed_classes() {
    let votes = [
        vote("marketing.promotion", 700, VoteSource::Content),
        vote("commerce.order", 650, VoteSource::Content),
        vote("commerce.order", 1000, VoteSource::Model),
    ];
    let got = combine(tax(), &votes, ALIGNED);
    assert_eq!(
        summary(&got.primary),
        ("commerce.order", Confidence::Likely, 750)
    );
    assert_eq!(got.secondary[0].class.as_str(), "marketing.promotion");
}

#[test]
fn an_obedient_model_cannot_demote_by_promoting_a_gated_class() {
    let rules = [
        vote("commerce.order", 700, VoteSource::Content),
        vote("account.otp", 690, VoteSource::Content),
    ];
    let mut wish = rules.to_vec();
    for def in tax().classes().iter().filter(|d| !d.id.is_unknown()) {
        wish.push(vote(def.id.as_str(), 1000, VoteSource::Model));
    }
    for gates in ALL_GATES {
        let before = combine(tax(), &rules, gates);
        let after = combine(tax(), &wish, gates);
        assert_eq!(after.primary.class.as_str(), "commerce.order");
        assert_eq!(after.primary.score, 800);
        assert_eq!(before.secondary, after.secondary);
    }
}

#[test]
fn unaligned_sensitive_classes_are_capped() {
    let votes = [with(
        vote("finance.bill", 950, VoteSource::Structured),
        &["structured_invoice"],
    )];
    let unaligned = primary(&votes, Gates::default());
    assert_eq!(
        summary(&unaligned),
        ("finance.bill", Confidence::Possible, 950)
    );
    assert_eq!(
        unaligned.reasons,
        ["structured_invoice", REASON_UNALIGNED_SENSITIVE]
    );
    let aligned = primary(&votes, ALIGNED);
    assert_eq!(
        summary(&aligned),
        ("finance.bill", Confidence::Certain, 950)
    );
    assert_eq!(aligned.reasons, ["structured_invoice"]);
}

#[test]
fn unaligned_gate_spares_plain_classes() {
    let got = primary(
        &[vote("commerce.order", 950, VoteSource::Structured)],
        Gates::default(),
    );
    assert_eq!(summary(&got), ("commerce.order", Confidence::Likely, 950));
    assert!(got.reasons.is_empty());
    let aligned = primary(
        &[vote("commerce.order", 950, VoteSource::Structured)],
        ALIGNED,
    );
    assert_eq!(aligned.confidence, Confidence::Certain);
    let welcome = primary(
        &[vote("account.welcome", 700, VoteSource::Content)],
        Gates::default(),
    );
    assert_eq!(welcome.confidence, Confidence::Likely);
}

#[test]
fn impersonation_caps_every_account_class() {
    let gates = Gates {
        aligned: true,
        impersonation: true,
    };
    let welcome = primary(&[vote("account.welcome", 700, VoteSource::Content)], gates);
    assert_eq!(
        summary(&welcome),
        ("account.welcome", Confidence::Possible, 700)
    );
    assert_eq!(welcome.reasons, [REASON_IMPERSONATION]);
    let otp = primary(&[vote("account.otp", 950, VoteSource::Structured)], gates);
    assert_eq!(otp.confidence, Confidence::Possible);
    assert_eq!(otp.reasons, [REASON_IMPERSONATION]);
    let both = primary(
        &[vote("account.otp", 950, VoteSource::Structured)],
        Gates {
            aligned: false,
            impersonation: true,
        },
    );
    assert_eq!(
        both.reasons,
        [REASON_UNALIGNED_SENSITIVE, REASON_IMPERSONATION]
    );
    let order = primary(&[vote("commerce.order", 700, VoteSource::Content)], gates);
    assert_eq!(order.confidence, Confidence::Likely);
    assert!(order.reasons.is_empty());
}

#[test]
fn sensitive_classes_need_more_than_domain_or_header_votes() {
    let domain = primary(
        &[
            vote("finance.bill", 800, VoteSource::Domain),
            vote("finance.bill", 700, VoteSource::Headers),
        ],
        ALIGNED,
    );
    assert_eq!(
        summary(&domain),
        ("finance.bill", Confidence::Possible, 950)
    );
    assert_eq!(domain.reasons, [REASON_DOMAIN_ONLY]);
    let content = primary(
        &[
            vote("finance.bill", 800, VoteSource::Domain),
            vote("finance.bill", 400, VoteSource::Content),
        ],
        ALIGNED,
    );
    assert_eq!(summary(&content), ("finance.bill", Confidence::Likely, 900));
    assert!(content.reasons.is_empty());
    let plain = primary(&[vote("travel.flight", 800, VoteSource::Domain)], ALIGNED);
    assert_eq!(plain.confidence, Confidence::Likely);
}

#[test]
fn gates_never_change_the_score_or_the_ranking() {
    let votes = [
        vote("finance.bill", 800, VoteSource::Content),
        vote("commerce.order", 700, VoteSource::Content),
    ];
    for gates in ALL_GATES {
        let got = combine(tax(), &votes, gates);
        assert_eq!(got.primary.class.as_str(), "finance.bill");
        assert_eq!(got.primary.score, 800);
        assert_eq!(got.secondary[0].class.as_str(), "commerce.order");
    }
}

#[test]
fn unknown_ids_are_ignored() {
    let votes = [
        vote("future.class", 950, VoteSource::Structured),
        vote("commerce.future", 950, VoteSource::Structured),
        ClassVote {
            class: ClassId::unknown(),
            score: 950,
            source: VoteSource::Structured,
            reasons: Vec::new(),
        },
    ];
    let got = combine(tax(), &votes, ALIGNED);
    assert_eq!(got.primary, ClassResult::unknown());
    assert!(got.secondary.is_empty());
    let mixed = [
        vote("future.class", 950, VoteSource::Content),
        vote("commerce.order", 400, VoteSource::Content),
    ];
    assert_eq!(
        summary(&primary(&mixed, ALIGNED)),
        ("commerce.order", Confidence::Possible, 400)
    );
}

#[test]
fn retired_classes_vote_for_their_successor() {
    let text = "version = \"1.1\"\n\
        [[class]]\nid = \"unknown\"\ncode = 0\nfamily = \"unknown\"\nsensitive = false\ndefinition = \"None.\"\nkind = \"notification\"\ntopics = []\n\
        [[class]]\nid = \"commerce.old\"\ncode = 30\nfamily = \"commerce\"\nsensitive = false\ndefinition = \"Old.\"\nkind = \"notification\"\ntopics = []\ndeprecated = \"1.1\"\nsuccessor = \"commerce.new\"\n\
        [[class]]\nid = \"commerce.new\"\ncode = 31\nfamily = \"commerce\"\nsensitive = false\ndefinition = \"New.\"\nkind = \"notification\"\ntopics = []\n\
        [[class]]\nid = \"commerce.gone\"\ncode = 32\nfamily = \"commerce\"\nsensitive = false\ndefinition = \"Gone.\"\nkind = \"notification\"\ntopics = []\ndeprecated = \"1.1\"\n";
    let t = Taxonomy::parse(text).expect("taxonomy");
    let got = combine(
        &t,
        &[
            vote("commerce.old", 500, VoteSource::Content),
            vote("commerce.new", 400, VoteSource::Content),
        ],
        ALIGNED,
    );
    assert_eq!(
        summary(&got.primary),
        ("commerce.new", Confidence::Likely, 600)
    );
    let gone = combine(
        &t,
        &[vote("commerce.gone", 900, VoteSource::Content)],
        ALIGNED,
    );
    assert_eq!(gone.primary, ClassResult::unknown());
}

#[test]
fn reasons_merge_in_vote_order_without_repeats() {
    let votes = [
        with(
            vote("commerce.order", 400, VoteSource::Headers),
            &["list_unsubscribe", "esp"],
        ),
        with(
            vote("marketing.promotion", 300, VoteSource::Content),
            &["sale"],
        ),
        with(
            vote("commerce.order", 700, VoteSource::Content),
            &["order_placed", "esp", "BAD", ""],
        ),
    ];
    let got = primary(&votes, ALIGNED);
    assert_eq!(got.reasons, ["list_unsubscribe", "esp", "order_placed"]);
}

#[test]
fn reasons_are_capped_and_gate_reasons_survive() {
    let many: Vec<String> = (0..40).map(|i| format!("rule_{i}")).collect();
    let refs: Vec<&str> = many.iter().map(String::as_str).collect();
    let votes = [
        with(vote("account.otp", 900, VoteSource::Content), &refs[..20]),
        with(
            vote("account.otp", 900, VoteSource::Structured),
            &refs[20..],
        ),
    ];
    let got = primary(
        &votes,
        Gates {
            aligned: false,
            impersonation: true,
        },
    );
    assert_eq!(got.reasons.len(), MAX_REASONS);
    assert_eq!(
        &got.reasons[MAX_REASONS - 2..],
        [REASON_UNALIGNED_SENSITIVE, REASON_IMPERSONATION]
    );
    assert_eq!(got.reasons[0], "rule_0");
    let plain = primary(
        &[with(
            vote("commerce.order", 900, VoteSource::Content),
            &refs,
        )],
        ALIGNED,
    );
    assert_eq!(plain.reasons.len(), MAX_REASONS);
}

#[test]
fn a_vote_cannot_forge_a_gate_reason_twice() {
    let votes = [with(
        vote("finance.bill", 700, VoteSource::Content),
        &[REASON_UNALIGNED_SENSITIVE, "bill_due"],
    )];
    let got = primary(&votes, Gates::default());
    assert_eq!(got.reasons, ["bill_due", REASON_UNALIGNED_SENSITIVE]);
}

#[test]
fn verify_votes_rules() {
    let ok = with(
        vote("commerce.order", 1000, VoteSource::Content),
        &["order_placed", "lang:en", "rule.v2"],
    );
    assert_eq!(verify_votes(std::slice::from_ref(&ok)), Ok(()));
    assert_eq!(verify_votes(&[]), Ok(()));
    let many = vec![ok.clone(); MAX_VOTES + 1];
    assert_eq!(verify_votes(&many), Err(ClassifyError::Vote("too_many")));
    assert_eq!(verify_votes(&vec![ok.clone(); MAX_VOTES]), Ok(()));
    let mut score = ok.clone();
    score.score = 1001;
    assert_eq!(verify_votes(&[score]), Err(ClassifyError::Vote("score")));
    let unknown = ClassVote {
        class: ClassId::unknown(),
        ..ok.clone()
    };
    assert_eq!(
        verify_votes(&[unknown]),
        Err(ClassifyError::Vote("unknown_class"))
    );
    for bad in [
        "",
        "Upper",
        "with space",
        "dash-ed",
        "é",
        &"a".repeat(MAX_REASON_BYTES + 1),
    ] {
        let v = with(ok.clone(), &[bad]);
        assert_eq!(verify_votes(&[v]), Err(ClassifyError::Vote("reason")));
    }
    let long = "a".repeat(MAX_REASON_BYTES);
    assert_eq!(verify_votes(&[with(ok.clone(), &[long.as_str()])]), Ok(()));
    let reasons: Vec<String> = (0..=MAX_REASONS).map(|i| format!("r{i}")).collect();
    let too_many = ClassVote { reasons, ..ok };
    assert_eq!(
        verify_votes(&[too_many]),
        Err(ClassifyError::Vote("reasons"))
    );
}

#[test]
fn errors_carry_no_content() {
    let v = with(
        vote("commerce.order", 500, VoteSource::Content),
        &["Secret Value 482913"],
    );
    let err = verify_votes(&[v]).expect_err("refused");
    let text = err.to_string();
    assert!(!text.contains("Secret") && !text.contains("482913"));
    assert_eq!(text, "vote rejected: reason");
}

#[test]
fn sources_rank_structured_first() {
    let ranks: Vec<(&str, u8)> = VoteSource::ALL
        .iter()
        .map(|s| (s.name(), s.rank()))
        .collect();
    assert_eq!(
        ranks,
        [
            ("structured", 4),
            ("content", 3),
            ("domain", 2),
            ("headers", 1),
            ("model", 0)
        ]
    );
    for s in VoteSource::ALL {
        assert_eq!(VoteSource::from_name(s.name()), Some(*s));
        assert_eq!(
            serde_json::to_string(s).expect("json"),
            format!("\"{}\"", s.name())
        );
    }
}

#[test]
fn votes_and_results_round_trip_as_json() {
    let v = with(
        vote("delivery.shipment", 800, VoteSource::Content),
        &["tracking"],
    );
    let json = serde_json::to_string(&v).expect("json");
    assert_eq!(serde_json::from_str::<ClassVote>(&json).expect("back"), v);
    let got = combine(tax(), &[v], ALIGNED);
    let json = serde_json::to_string(&got).expect("json");
    assert_eq!(serde_json::from_str::<Combined>(&json).expect("back"), got);
    assert!(
        serde_json::from_str::<ClassVote>(&json.replace("delivery.shipment", "Bad Id")).is_err()
    );
}

#[test]
fn gates_for_input_read_the_trust_state() {
    let aligned = bento_extract::testing::aligned("example.com", "s", "b");
    assert_eq!(Gates::for_input(&aligned, false), ALIGNED);
    let plain = bento_extract::testing::message("s", "b");
    assert_eq!(
        Gates::for_input(&plain, true),
        Gates {
            aligned: false,
            impersonation: true
        }
    );
    assert_eq!(
        Gates::default(),
        Gates {
            aligned: false,
            impersonation: false
        }
    );
}

const CLASSES: &[&str] = &[
    "account.otp",
    "account.welcome",
    "commerce.order",
    "commerce.receipt",
    "delivery.shipment",
    "finance.bill",
    "health.appointment",
    "marketing.promotion",
    "person.direct",
    "social.digest",
    "future.class",
];

fn arb_vote() -> impl Strategy<Value = ClassVote> {
    (
        0..CLASSES.len(),
        0u16..=1200,
        0..VoteSource::ALL.len(),
        proptest::collection::vec("[a-z_]{1,6}|[A-Z ]{1,4}", 0..4),
    )
        .prop_map(|(c, score, s, reasons)| ClassVote {
            class: ClassId::new(CLASSES[c]).expect("id"),
            score,
            source: VoteSource::ALL[s],
            reasons,
        })
}

fn arb_gates() -> impl Strategy<Value = Gates> {
    (any::<bool>(), any::<bool>()).prop_map(|(aligned, impersonation)| Gates {
        aligned,
        impersonation,
    })
}

fn shape(c: &Combined) -> Vec<(String, Confidence, u16)> {
    std::iter::once(&c.primary)
        .chain(&c.secondary)
        .map(|r| (r.class.to_string(), r.confidence, r.score))
        .collect()
}

proptest! {
    #[test]
    fn combine_is_deterministic_and_keeps_its_bounds(votes in proptest::collection::vec(arb_vote(), 0..40), gates in arb_gates()) {
        let a = combine(tax(), &votes, gates);
        let b = combine(tax(), &votes, gates);
        prop_assert_eq!(&a, &b);
        prop_assert!(a.secondary.len() <= MAX_SECONDARY);
        prop_assert!(a.primary.class.is_unknown() || a.primary.score >= POSSIBLE);
        let all: Vec<&ClassResult> = std::iter::once(&a.primary).chain(&a.secondary).collect();
        for (i, r) in all.iter().enumerate() {
            prop_assert!(r.score <= MAX_SCORE);
            prop_assert!(r.reasons.len() <= MAX_REASONS);
            prop_assert!(r.reasons.iter().all(|x| is_reason(x)));
            prop_assert!(r.class.as_str() != "future.class");
            if i > 0 {
                prop_assert!(!r.class.is_unknown() && r.score >= POSSIBLE && r.score <= all[i - 1].score);
                prop_assert!(all[..i].iter().all(|p| p.class != r.class));
            }
            if tax().is_sensitive(&r.class) && !gates.aligned {
                prop_assert_eq!(r.confidence, Confidence::Possible);
            }
            if r.class.family() == "account" && gates.impersonation {
                prop_assert_eq!(r.confidence, Confidence::Possible);
            }
            if r.confidence == Confidence::Certain {
                prop_assert!(gates.aligned);
                prop_assert!(votes.iter().any(|v| v.class == r.class && v.source == VoteSource::Structured && v.score >= CERTAIN));
            }
        }
    }

    #[test]
    fn vote_order_changes_only_reason_order(votes in proptest::collection::vec(arb_vote(), 0..40), gates in arb_gates()) {
        let forward = combine(tax(), &votes, gates);
        let mut reversed = votes.clone();
        reversed.reverse();
        let backward = combine(tax(), &reversed, gates);
        prop_assert_eq!(shape(&forward), shape(&backward));
    }

    #[test]
    fn an_obedient_model_moves_no_gate(votes in proptest::collection::vec(arb_vote(), 0..20), gates in arb_gates()) {
        let rules: Vec<ClassVote> = votes.into_iter().filter(|v| v.source != VoteSource::Model).collect();
        let mut wish = rules.clone();
        for class in CLASSES {
            wish.push(vote(class, 1000, VoteSource::Model));
        }
        let before = combine::ranked(tax(), &rules, gates);
        let after = combine::ranked(tax(), &wish, gates);
        prop_assert_eq!(before.len(), after.len());
        for new in &after {
            let old = before.iter().find(|r| r.class == new.class);
            prop_assert!(old.is_some());
            let old = old.expect("present");
            if tax().is_sensitive(&new.class) || new.class.family() == "account" {
                prop_assert_eq!(new, old);
            } else {
                prop_assert!(new.score >= old.score && new.score - old.score <= MODEL_CAP);
                prop_assert!(new.confidence != Confidence::Certain || old.confidence == Confidence::Certain);
            }
        }
    }
}
