<!-- hand-written · loads always · how to cut a release; detail in README.md "Releasing" and docs/architecture/runtime.md (Self-update) -->
# Releasing

- A release is a pushed tag and nothing else: `vX.Y.Z` (stable) or `vX.Y.Z-beta.N` (test version, N ≥ 1, no leading zeros). Never bump the version in `Cargo.toml` by hand and never commit a version bump for a release; the release workflow writes the tag's version into its own checkout (`scripts/apply-release-version.sh`).
- For a test build of work in progress, tag that commit `vX.Y.Z-beta.N` where `X.Y.Z` is the next planned stable version and N one higher than the last beta of it; only users with Settings → "Receive test versions" get it.
- A stable `vX.Y.Z` deletes every pre-release `≤ X.Y.Z` (release and tag) after it is published; betas of a higher version stay.
- Pushing a tag publishes to every user on that channel: ask the owner before creating or pushing any tag.
