//! The paths banned only in crates/easy_harvest_core/clippy.toml (RSDESIGN-04). Under the root
//! clippy.toml clippy reports none of them; under core's it must report each.

use std::path::Path;

fn fs_functions(p: &Path) {
    let _ = std::fs::canonicalize(p);
    let _ = std::fs::copy(p, p);
    let _ = std::fs::create_dir(p);
    let _ = std::fs::create_dir_all(p);
    let _ = std::fs::exists(p);
    let _ = std::fs::hard_link(p, p);
    let _ = std::fs::metadata(p);
    let _ = std::fs::read(p);
    let _ = std::fs::read_dir(p);
    let _ = std::fs::read_link(p);
    let _ = std::fs::read_to_string(p);
    let _ = std::fs::remove_dir(p);
    let _ = std::fs::remove_dir_all(p);
    let _ = std::fs::remove_file(p);
    let _ = std::fs::rename(p, p);
    let _ = std::fs::set_permissions(p, std::fs::metadata(p).unwrap().permissions());
    let _ = std::fs::set_times(p, std::fs::FileTimes::new());
    let _ = std::fs::set_times_nofollow(p, std::fs::FileTimes::new());
    #[allow(deprecated)]
    let _ = std::fs::soft_link(p, p);
    let _ = std::fs::symlink_metadata(p);
    let _ = std::fs::write(p, b"");
}
fn fs_open(p: &Path) {
    let _ = std::fs::File::open(p);
    let _ = std::fs::File::create(p);
    let _ = std::fs::File::create_new(p);
    let _ = std::fs::OpenOptions::new().read(true).open(p);
}
fn net() {
    let _ = std::net::TcpListener::bind("127.0.0.1:0");
    let _ = std::net::TcpStream::connect("127.0.0.1:1");
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], 1));
    let _ = std::net::TcpStream::connect_timeout(&addr, std::time::Duration::ZERO);
    let _ = std::net::UdpSocket::bind("127.0.0.1:0");
}
fn process() {
    let _ = std::process::Command::new("true");
}
fn env() {
    let _ = std::env::var("X");
    let _ = std::env::var_os("X");
    let _ = std::env::vars();
    let _ = std::env::vars_os();
}
fn thread() {
    let _ = std::thread::spawn(|| {});
    let _ = std::thread::Builder::new().spawn(|| {});
}
fn instant_now() {
    let _ = std::time::Instant::now();
}
