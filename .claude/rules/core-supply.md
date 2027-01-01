---
paths:
  - ".github/workflows/**"
  - "requirements*.txt"
  - "pyproject.toml"
  - "uv.lock"
  - "Cargo.toml"
  - "Cargo.lock"
  - "go.mod"
  - "go.sum"
  - "mix.exs"
  - "mix.lock"
  - "package.json"
  - "package-lock.json"
  - "pnpm-lock.yaml"
  - "yarn.lock"
  - "**/build.gradle*"
  - "libs.versions.toml"
---
<!-- GENERATED v1 by core/scripts/fetch-rules; do not edit. Edit the playbook, or override paths in buenzli.toml. Sources, in order:
  agent-buenzli 27cb675705e9a66d6062b0411f4aee5398858a61 core/rules/core-supply.md
-->

<!-- core/rules/core-supply.md · loads on workflow files, dependency manifests and lock files, where the pin and the version are chosen -->

# Supply chain

`(policy)` marks a rule that rests on a project decision, not on an official doc; a project overlay may record a different decision. These rules name no language; each tool named is an example of the ecosystem's own form.

## Versions, pins and age

- **SUPPLY-01** `(policy)` In CI and release jobs a tool or dependency is pinned by hash or by a checked integrity record (a lock file with hashes installed with hash checking, such as `uv pip compile --generate-hashes` then `uv pip install --require-hashes` into a venv; the ecosystem's checksum database or lock integrity, such as `go.sum` (also for `go run pkg@version`), `Cargo.lock` with `--locked`, npm `integrity`, `mix.lock` checksums; a container image by digest; a binary checked against its SHA256); an action pinned by its commit does not pin what it downloads, so read it at each bump; `pipx run` and `uvx`, which take no hashes, are not the route in CI; locally and in hooks a version pin is enough. *prevents* a bare version pin leaving the tool's own dependencies floating in a job that holds write scopes and tokens, and a file added later to the same version going unseen. *(review: does every tool a CI or release job installs or runs come from a hash-checked lock, a checksum database, a digest or a checked SHA256?)*
- **SUPPLY-02** `(policy)` A new version of a tool or dependency is taken no earlier than 3 days after its publication, the date read from the registry (PyPI `upload_time`, crates.io `created_at`, the Go module proxy `.info` `Time`, Hex `inserted_at`, the npm registry `time`). *prevents* a malicious release being installed before it is found and pulled. *(planned check: the tools' own settings: Cargo `registry.global-min-publish-age` (cargo 1.100 or newer, a duration such as `3 days`, read 2026-12-25; the only one here that also stops a hand edit of the manifest; a version already in `Cargo.lock` stays), Dependabot `cooldown` (version updates only; its default of 3 days, read 2026-12-17, does not apply to security updates), Renovate `minimumReleaseAge` (the default `vulnerabilityAlerts` has none) and uv `exclude-newer` (a duration such as `3 days`, read 2026-12-17 from their documentation; as policy, none of these three gates a hand edit))*
- **SUPPLY-03** `(policy)` A security fix may be taken before the 3 days when an advisory (GHSA, RustSec, OSV, vendor) or the maintainers' announcement names that version as the fix, it comes from the same package and repository as before, new dependencies, changed build or install scripts (`build.rs`, `postinstall`, `setup.py`) and new maintainers were checked, the whole diff need not be read, and the commit or PR names the advisory id or link; any other urgent case needs the owner's explicit approval noted in the commit, and SUPPLY-01 applies regardless. *prevents* the age rule leaving a known vulnerability open, and the exception becoming the way in. *(review: does the commit name the advisory, and were dependencies, install scripts and maintainers checked?)*
- **SUPPLY-04** `(policy)` A new dependency, framework or tool comes in at the latest stable version that SUPPLY-02 and the project's toolchain and locked dependencies allow, looked up in the registry, never from memory, and is used the way the official docs of that version recommend; what the project already has is updated in a change of its own, never in passing. *prevents* an outdated version or a retired API taken from what an agent remembers. *(review: which registry entry and which docs page was read?)*
