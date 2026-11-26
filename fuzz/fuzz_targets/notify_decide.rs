#![no_main]

use bento_notify::{
    LocalClock, MessageNotice, NotifyAction, NotifyInput, NotifySettings, PersonPrefs,
    PresenceSnapshot, RateState, Target, decide,
};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    type Input = (
        MessageNotice,
        NotifySettings,
        PersonPrefs,
        PresenceSnapshot,
        RateState,
        LocalClock,
        Target,
    );
    let Ok((m, s, p, presence, rate, clock, target)) = postcard::from_bytes::<Input>(data) else {
        return;
    };
    let input = NotifyInput {
        message: &m,
        settings: &s,
        person: &p,
        presence: &presence,
        clock,
        target,
    };
    let out = decide(&input, &rate);
    if !m.fresh {
        assert_eq!(out.decision.action, NotifyAction::None);
    }
    assert_eq!(decide(&input, &rate), out);
});
