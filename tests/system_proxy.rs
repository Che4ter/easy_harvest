//! The proxy of the system settings reaches both HTTP clients. `reqwest` reads it only with its
//! feature `system-proxy`, and without the feature the app cannot connect where a proxy is
//! mandatory, although the browser can. No proxy can be set for a test, so this looks at what the
//! feature brings in.

/// The dependencies of the package `name` in `Cargo.lock`.
fn locked_dependencies(name: &str) -> Vec<&'static str> {
    let header = format!("name = \"{name}\"");
    let package = include_str!("../Cargo.lock")
        .split("[[package]]")
        .find(|package| package.lines().any(|line| line == header))
        .unwrap_or_else(|| panic!("no package {name}"));
    package
        .lines()
        .filter_map(|line| line.trim().strip_prefix('"')?.strip_suffix("\","))
        .collect()
}

#[test]
fn the_http_clients_read_the_proxy_of_windows_and_macos() {
    let found = locked_dependencies("hyper-util");
    for reader in ["windows-registry", "system-configuration"] {
        assert!(
            found.iter().any(|d| d.split(' ').next() == Some(reader)),
            "{reader} is missing in {found:?}"
        );
    }
}
