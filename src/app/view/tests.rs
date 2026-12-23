use super::*;

#[test]
fn an_update_this_copy_cannot_install_is_told_without_a_button() {
    let state = UpdateState::AvailableByHand {
        tag: "v1.13.0-beta.2".into(),
    };
    assert_eq!(
        update_text(&state).as_deref(),
        Some(
            "Version 1.13.0-beta.2 is available. This copy cannot update itself because its folder is write-protected. Ask your IT or install it by hand."
        )
    );
    assert_eq!(update_button(&state), None);
    assert!(update_banner(&state).is_some(), "the link is there");
}

#[test]
fn nothing_is_offered_while_updates_are_switched_off() {
    assert!(update_banner(&UpdateState::SwitchedOff).is_none());
}
