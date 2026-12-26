//! Never run. Each function calls one path banned in the root `clippy.toml` (here) or only in
//! core's (`core_bans`); the script expects clippy to report every path of the file it checks.
//! Add a line when a `clippy.toml` gains a path.
#![allow(unused, dead_code)]

mod core_bans;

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
async fn response_bytes(r: reqwest::Response) {
    let _ = r.bytes().await;
}
async fn response_text(r: reqwest::Response) {
    let _ = r.text().await;
}
async fn response_json(r: reqwest::Response) {
    let _ = r.json::<()>().await;
}
fn unbounded_channel() {
    let _ = tokio::sync::mpsc::unbounded_channel::<()>();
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
fn jiff_timestamp_now() {
    let _ = jiff::Timestamp::now();
}
fn jiff_zoned_now() {
    let _ = jiff::ZonedDateTime::now();
}
fn system_time_now() {
    let _ = std::time::SystemTime::now();
}
fn thread_sleep() {
    std::thread::sleep(std::time::Duration::ZERO);
}
