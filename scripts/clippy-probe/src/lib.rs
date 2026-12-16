//! Never run. Each function calls one path banned in `clippy.toml`; the script expects
//! clippy to report every one. Add a line here when `clippy.toml` gains a path.
#![allow(unused, dead_code)]

fn box_leak() {
    let _ = Box::leak(Box::new(0_u8));
}
fn vec_leak() {
    let _ = Vec::<u8>::new().leak();
}
fn string_leak() {
    let _ = String::new().leak();
}
fn accept_certs() {
    let _ = reqwest::ClientBuilder::new().danger_accept_invalid_certs(true);
}
fn accept_hostnames() {
    let _ = reqwest::ClientBuilder::new().danger_accept_invalid_hostnames(true);
}
fn tls_accept_certs() {
    let _ = reqwest::ClientBuilder::new().tls_danger_accept_invalid_certs(true);
}
fn tls_accept_hostnames() {
    let _ = reqwest::ClientBuilder::new().tls_danger_accept_invalid_hostnames(true);
}
async fn reqwest_get() {
    let _ = reqwest::get("http://localhost").await;
}
fn client_new() {
    let _ = reqwest::Client::new();
}
fn handle_block_on(h: tokio::runtime::Handle) {
    h.block_on(async {});
}
fn futures_block_on() {
    futures::executor::block_on(async {});
}
fn local_now() {
    let _ = chrono::Local::now();
}
fn utc_now() {
    let _ = chrono::Utc::now();
}
fn jiff_timestamp_now() {
    let _ = jiff::Timestamp::now();
}
fn jiff_zoned_now() {
    let _ = jiff::ZonedDateTime::now();
}
fn system_time_now() {
    let _ = std::time::SystemTime::now();
}
