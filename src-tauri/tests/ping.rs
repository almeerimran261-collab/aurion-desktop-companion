use aurion_app_lib::commands;

#[test]
fn ping_returns_pong() {
    assert_eq!(commands::ping(), "pong");
}
