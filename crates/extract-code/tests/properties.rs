//! Property tests: no panic, deterministic output, at most one verifiable entity and no planted
//! value in explain output, on arbitrary and on code-like messages.

use bento_extract::testing::message;
use bento_extract::{Extractor, Prepared, verify_entities};
use bento_extract_code::CodeExtractor;
use bento_input::{HeaderSignal, HeaderSignals, MachineCode, MachineField, MessageInput, verify};
use bento_lexicon::Lexicon;
use proptest::prelude::*;

const PIECES: &[&str] = &[
    "code",
    "Code:",
    "verification code",
    "код",
    "код подтверждения",
    "验证码",
    "認証コード",
    "인증번호",
    "promo code",
    "промокод",
    "order",
    "Заказ №",
    "#",
    "•••• ",
    "ending in",
    "$",
    "₽",
    "%",
    "pcs",
    "Street",
    "©",
    "Unsubscribe",
    "valid for",
    "действителен",
    "10 minutes",
    "10 минут",
    "分钟内有效",
    "sign in",
    "payment",
    "reset your password",
    "backup codes",
    "https://example.com/v?c=",
    "@example.com",
    "#482913",
    "482913",
    "482-913",
    "482 913",
    "４８２９１３",
    "𝟒𝟖𝟐𝟗𝟏𝟑",
    "48291З",
    "4829l3",
    "K7P2QX",
    "2026",
    "2026-11-25",
    "25.11.2026",
    "12:30",
    "1230 h",
    "v2.14.3",
    "+1 555 010 4477",
    "x2",
    "Code128",
    " ",
    " ",
    "\n",
    ".",
    ",",
    ":",
    "é",
    "日",
    "\t",
    "\u{200D}",
    "\u{0338}",
    "\u{3164}",
    "๐",
    "丨",
    "○",
    "\u{2009}",
    "example.com/",
    "?code=",
    "@",
    "*",
    "…",
    "at checkout",
    "20% off",
    "Flash sale",
    "---------- Forwarded message ---------\n",
];

fn run(input: &MessageInput) {
    let lexicon = Lexicon::embedded().unwrap();
    let prepared = Prepared::new(input, lexicon);
    let extractor = CodeExtractor::new();
    let first = extractor.extract(&prepared);
    let second = extractor.extract(&prepared);
    assert_eq!(first, second);
    assert!(first.len() <= 1);
    assert!(
        first
            .iter()
            .all(|e| e.grade.is_none() && e.extractor == "code")
    );
    assert_eq!(verify_entities(input, &first), Ok(()));
    let explained = format!("{:?}", extractor.explain(&prepared));
    assert!(!explained.contains("482913"));
    assert!(!explained.contains("K7P2QX"));
    assert_eq!(explained, format!("{:?}", extractor.explain(&prepared)));
}

fn code_like() -> impl Strategy<Value = MessageInput> {
    let text = prop::collection::vec(prop::sample::select(PIECES), 0..40).prop_map(|p| p.concat());
    (
        text.clone(),
        text,
        any::<u16>(),
        prop::collection::vec(any::<bool>(), 0..8),
        any::<bool>(),
    )
        .prop_map(|(subject, body, bits, flags, machine)| {
            let mut input = message(&subject.replace(['\n', '\t'], " "), &body);
            input.header =
                HeaderSignals::from_bits(u64::from(bits) & ((1 << (HeaderSignal::ALL.len())) - 1));
            for (block, flag) in input.blocks.iter_mut().zip(flags) {
                block.emphasis = flag;
                block.below_forward = !flag && block.text.len() % 3 == 0;
                block.in_footer = flag && block.text.len() % 5 == 0;
            }
            if machine {
                input.machine_codes = vec![MachineCode {
                    field: MachineField::OtpToken,
                    code: "73-9104".into(),
                    origin: Some("example.com".into()),
                    covered: body.len() % 2 == 0,
                }];
            }
            input
        })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    #[test]
    fn code_like_messages_are_safe(input in code_like()) {
        prop_assume!(verify(&input).is_ok());
        run(&input);
    }

    #[test]
    fn arbitrary_messages_are_safe(subject in "\\PC{0,80}", body in "(\\PC|\n){0,400}") {
        let input = message(&subject, &body);
        prop_assume!(verify(&input).is_ok());
        run(&input);
    }
}
