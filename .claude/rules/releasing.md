<!-- hand-written · loads always · how to cut a release; detail in docs/development.md "Releasing" and docs/architecture/runtime.md (Self-update) -->
# Releasing

- A release is a pushed tag and nothing else: `vX.Y.Z` (stable) or `vX.Y.Z-beta.N` (test version, N ≥ 1, no leading zeros). Never bump the version in `Cargo.toml` by hand and never commit a version bump for a release; the release workflow writes the tag's version into its own checkout (`scripts/apply-release-version.sh`).
- For a test build of work in progress, tag that commit `vX.Y.Z-beta.N` where `X.Y.Z` is the next planned stable version and N one higher than the last beta of it; only users with Settings → "Receive test versions" get it.
- A stable `vX.Y.Z` deletes the test versions `-beta.N` of `X.Y.Z` and lower (release and tag) after it is published. Betas of a higher version and pre-releases with another name stay.
- The notes are the commit titles since the version before, unless the release has some already. To write them by hand, make a draft before the tag is pushed: `gh release create <tag> --draft --notes-file <file>`, with `--prerelease` for a test version. The workflow keeps its text and uploads into this draft.
- The release runs `cargo-deny` and publishes nothing if it fails. So before a stable release look at the last weekly run of the workflow `cargo-deny` (known vulnerabilities). GitHub mails a failed run only to the person who last changed the cron line, and switches the schedule off after 60 days without activity in the repository.
- Pushing a tag publishes to every user on that channel: ask the owner before creating or pushing any tag.
