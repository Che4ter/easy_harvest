> **Status (2026-12-23):** current — for developers: building on each system, cross-compiling for Windows, and releasing.

# Development

How the code is organised is in [architecture/README.md](architecture/README.md).

## Building

You need Rust 1.100 or newer (stable). Windows and macOS need no other libraries. Linux needs the headers of GTK 3 and D-Bus for the tray icon:

```sh
# Fedora / RHEL
sudo dnf install gtk3-devel dbus-devel

# Ubuntu / Debian
sudo apt install libgtk-3-dev libdbus-1-dev
```

Then, on every system:

```sh
cargo run --release
```

A build from source shows the version in `Cargo.toml`. That number is not raised for a release, so it can be lower than the release with the same code. The app then offers that release as an update.

### App bundle for macOS

With a bundle the app appears in Finder and Spotlight. Install [`cargo-bundle`](https://github.com/burtonageo/cargo-bundle) and run it:

```sh
cargo install cargo-bundle --version 0.12.0 --locked
cargo bundle --release
```

This makes `target/release/bundle/osx/Easy Harvest.app`. Drag it to `/Applications`.

### Windows program from Linux

Install the target and the MinGW toolchain once:

```sh
rustup target add x86_64-pc-windows-gnu

# Fedora / RHEL
sudo dnf install mingw64-gcc

# Ubuntu / Debian
sudo apt install gcc-mingw-w64-x86-64
```

Then build:

```sh
cargo build --release --target x86_64-pc-windows-gnu
```

This makes `target/x86_64-pc-windows-gnu/release/easy_harvest.exe`.

## Releasing

A release is a pushed tag. Nothing else is edited by hand.

- Stable: `git tag vX.Y.Z && git push origin vX.Y.Z`
- Test version (beta): `git tag vX.Y.Z-beta.1 && git push origin vX.Y.Z-beta.1`. The next one is `-beta.2`.

### Release notes

The notes are the commit titles since the version before. To write them by hand, make a draft before you push the tag, for a beta with `--prerelease`:

```sh
gh release create vX.Y.Z --draft --notes-file <file>
```

The workflow keeps this text.

### Before a stable release

The release runs `cargo-deny` and publishes nothing if it fails. So open the workflow `cargo-deny` on GitHub and look at the last weekly run. It looks up known vulnerabilities of the dependencies every Monday.

GitHub mails a failed run only to the person who last changed its cron line. It switches the schedule off after 60 days without activity in the repository. If the last run is older than a week, enable the workflow again and start it by hand.

The workflow `Latest dependencies` tests every Monday with the newest versions of the dependencies. A failure there stops no release, but it shows which update will need work.

### What the workflow does

1. It accepts only `vMAJOR.MINOR.PATCH` and `vMAJOR.MINOR.PATCH-beta.N` (N ≥ 1, no leading zeros) and fails on any other tag.
2. It writes the tag's version into `Cargo.toml` and `Cargo.lock` of its own checkout before building. The version in the repository is not bumped.
3. It uploads the files to a draft. The release becomes public when all files are there and `cargo-deny` has passed. A beta becomes a GitHub pre-release.
4. After a stable `vX.Y.Z` is published, it deletes the test versions `-beta.N` of `X.Y.Z` and lower, release and tag. Pre-releases with another name stay.

### Who gets which version

The app offers a beta only to users who turned on **Settings → Receive test versions**. Everyone else is offered stable releases only.

A beta user is moved to the next higher stable release (for `1.14.0-beta.2` that is `1.14.0`). There are no downgrades.
