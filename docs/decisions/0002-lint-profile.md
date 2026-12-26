---
status: proposed
date: 2026-12-16
decision-makers: owner
category: quality
accepted-risk: false
---

# Lint profile for easy_harvest

## Context and Problem Statement

easy_harvest had no `[lints]` table: only clippy's defaults ran, and four
`#[allow]` attributes had no reason. The Rust quality rebuild
([design](../superpowers/specs/2026-12-16-rust-quality-design.md), section 6.3)
asks for a lint profile in `Cargo.toml` that starts from Microsoft's
M-STATIC-VERIFICATION and decides each lint against easy_harvest's measured
findings. The counts are from the [quality baseline](../quality/baseline-2026-12-16.md)
(deduplicated by lint, file, line and column, union of the Linux and Windows
targets); lints outside the baseline set were counted with one extra clippy run
over both targets on the same code.

## Decision Drivers

* Zero warnings on both targets after every commit: a lint is switched on only
  in the commit that makes it clean.
* No noise that teaches agents to sprinkle `#[must_use]` or `#[expect]` (design anti-goal).
* No behaviour change in a lint commit.
* The work that a lint needs and cannot get mechanically becomes a named,
  reviewable rebuild branch, not a blanket suppression.

## Considered Options

* Take M-STATIC-VERIFICATION as is, nursery included, and suppress every
  finding with `#[expect]`.
* Decide each lint: switch it on now, defer it to a rebuild theme, or drop it.
* Stay with clippy's defaults.

## Decision Outcome

Chosen option: "decide each lint", because it is the only option that keeps
the zero-warning gate and still records what the remaining findings need.

### Decisions

* **now**: the lint is on in `Cargo.toml` and the code is clean. Applied by
  `cargo clippy --fix` or by a handful of hand edits that keep behaviour.
* **rebuild theme `<name>`**: the lint needs real work. It stays `allow` (group
  lints) or absent (restriction lints) until the theme's branch makes it clean
  and switches it on. Plan 2 takes every such row as its work list.
* **drop**: noise for this application; reason given, judged on the measured sites.

Rebuild themes:

| Theme | Scope |
|---|---|
| `panics` | `unwrap`/`expect`/`panic!`/indexing in non-test code; `# Panics` docs for what remains |
| `numerics` | lossy numeric casts and exact float comparison |
| `docs` | `# Errors` docs, for the crates that become libraries in the crate split |
| `structure` | long functions, bool-heavy structs, visibility (`pub` that is not reachable) |
| `errors` | error handling and reporting: `Result<_, String>`, discarded errors, ad-hoc `eprintln!` |
| `api-shape` | function signatures (owned vs borrowed parameters) |
| `ci-hardening` | CI and supply-chain checks not yet wired: zizmor, cargo-machete or cargo-shear, tests over the workflows, a macOS clippy job, shellcheck, the probe's `Cargo.lock` under cargo-deny and dependabot |

Profile variants (design 6.3): easy_harvest uses the **application** variant.
The **library** variant differs in three lints, which are on there because they
document a public API for other crates: `must_use_candidate`, `missing_errors_doc`,
`missing_panics_doc`. In the application variant `must_use_candidate` is dropped;
the other two are rebuild themes because the crate split turns parts of
easy_harvest into library crates.

The groups `cargo`, `complexity`, `correctness`, `pedantic`, `perf`, `style` and
`suspicious` are on at `warn`, `priority = -1`. `nursery` stays off as a group
(M-STATIC-VERIFICATION marks it optional, with more false positives); nursery
lints are on only where named below. `literal_string_with_formatting_args` is
`allow`, as M-STATIC-VERIFICATION sets it. `allow_attributes` and
`allow_attributes_without_reason` are `deny`: a suppression is always
`#[expect(lint, reason = "...")]`.

| Lint | Group | Baseline count | Decision (now / rebuild theme <name> / drop) | Reason |
|---|---|---:|---|---|
| `clippy::must_use_candidate` | pedantic | 117 | drop | app crate: no external callers who could ignore a result; 117 `#[must_use]` would be noise |
| `clippy::indexing_slicing` | restriction | 101 | rebuild theme `panics` | 96 of 101 in tests; scope to parsing and I/O modules after the split, not app-wide |
| `clippy::doc_markdown` | pedantic | 93 | now | the sites are real code names (`project_id`, message variants) |
| `clippy::missing_errors_doc` | pedantic | 39 | rebuild theme `docs` | library variant only; write them when the crates split |
| `clippy::map_unwrap_or` | pedantic | 35 | now | `cargo clippy --fix`; same evaluation order |
| `clippy::option_if_let_else` | nursery | 29 | drop | nursery; the `map_or_else` rewrite of `if let` reads worse at most sites |
| `clippy::assert_is_empty` | pedantic | 23 | drop | test-only; the fix needs a typed empty value at each site (`[] as [CardKey; 0]`) |
| `clippy::cast_possible_truncation` | pedantic | 22 | rebuild theme `numerics` | each cast needs a checked conversion or a stated bound |
| `clippy::too_many_lines` | pedantic | 26 | rebuild theme `structure` | functions up to 658 lines (the survey counted 20; 26 once the lint ran on all targets); splitting them is refactoring |
| `clippy::ignore_without_reason` | pedantic | 19 | now | reason strings on the live-API tests |
| `clippy::missing_const_for_fn` | nursery | 19 | drop | nursery; `const` on app functions buys nothing |
| `clippy::uninlined_format_args` | pedantic | 18 | now | `cargo clippy --fix` |
| `clippy::cast_lossless` | pedantic | 16 | now | `From` conversions, identical results |
| `clippy::wildcard_imports` | pedantic | 14 | now | explicit imports; needed before the crate split |
| `redundant_imports` | rustc | 14 | now | imports removed |
| `clippy::assertions_on_result_states` | restriction | 10 | now | test asserts become `unwrap`/`unwrap_err` (21 after `Debug` was added) |
| `clippy::cast_sign_loss` | pedantic | 9 | rebuild theme `numerics` | needs checked conversions |
| `clippy::if_not_else` | pedantic | 9 | now | branches swapped |
| `clippy::default_trait_access` | pedantic | 8 | now | named `Type::default()` |
| `clippy::single_match_else` | pedantic | 8 | now | `if let`/`let else` |
| `clippy::assigning_clones` | pedantic | 7 | now | `clone_from` |
| `clippy::suboptimal_flops` | nursery | 7 | drop | `mul_add` changes rounding; 6 of 7 sites are test tolerances |
| `clippy::too_long_first_doc_paragraph` | nursery | 7 | now | one-line summary paragraphs |
| `clippy::cast_precision_loss` | pedantic | 6 | rebuild theme `numerics` | needs a decision per site |
| `clippy::missing_panics_doc` | pedantic | 6 | rebuild theme `panics` | the panics themselves go first |
| `missing_debug_implementations` | rustc | 6 | now | derived, or manual with `finish_non_exhaustive` |
| `clippy::cargo_common_metadata` | cargo | 5 | now | `publish = false`: not a crates.io package |
| `clippy::redundant_closure_for_method_calls` | pedantic | 5 | now | `cargo clippy --fix` |
| `clippy::allow_attributes_without_reason` | restriction | 4 | now (deny) | the 4 sites became `#[expect]` with a reason |
| `clippy::ignored_unit_patterns` | pedantic | 4 | now | `()` patterns |
| `clippy::manual_let_else` | pedantic | 4 | now | `let else` |
| `clippy::redundant_clone` | nursery | 4 | now | clones removed |
| `clippy::redundant_pub_crate` | nursery | 4 | drop | conflicts with `unreachable_pub`, which theme `structure` takes |
| `clippy::borrow_as_ptr` | pedantic | 3 | now | `&raw mut`/`&raw const` (Windows) |
| `clippy::clone_on_ref_ptr` | restriction | 3 | now | `Arc::clone(&x)` |
| `clippy::float_cmp` | pedantic | 3 | rebuild theme `numerics` | one exact change check in settings, two test asserts; needs a stated tolerance or an `#[expect]` |
| `clippy::format_collect` | pedantic | 3 | now | hex string via `write!` |
| `clippy::if_then_some_else_none` | restriction | 3 | now | `then_some` on constants |
| `clippy::needless_collect` | nursery | 3 | drop | nursery; one site collects to end a borrow of `self` |
| `clippy::needless_pass_by_value` | pedantic | 3 | rebuild theme `api-shape` | one site is an iced callback signature; the other two are the owned parameters of a public constructor |
| `clippy::struct_excessive_bools` | pedantic | 3 | rebuild theme `structure` | app state and form structs; one is an API DTO |
| `clippy::bool_to_int_with_if` | pedantic | 2 | now | `u8::from` |
| `clippy::elidable_lifetime_names` | pedantic | 2 | now | `'_` |
| `clippy::implicit_hasher` | pedantic | 2 | drop | app-internal maps; a hasher type parameter adds noise |
| `clippy::items_after_statements` | pedantic | 2 | now | `use` and `const` moved up |
| `clippy::map_err_ignore` | restriction | 2 | rebuild theme `errors` (done) | the typed validation errors keep the parse error as their source |
| `clippy::match_same_arms` | pedantic | 2 | now | owner, 2026-12-16: on, the existing groups under `#[expect]`; new duplicates are reviewed |
| `clippy::multiple_crate_versions` | cargo | 2 | drop | duplicates come from iced and windows dependencies; cargo-deny reports them instead |
| `clippy::unreadable_literal` | pedantic | 2 | now | digit separators |
| `clippy::cast_possible_wrap` | pedantic | 1 | rebuild theme `numerics` | with the other casts |
| `clippy::duration_suboptimal_units` | pedantic | 1 | now | `Duration::from_mins` |
| `clippy::format_push_string` | pedantic | 1 | now | suffix built before `format!` |
| `clippy::implicit_clone` | pedantic | 1 | now | `clone()` |
| `clippy::iter_on_single_items` | nursery | 1 | drop | nursery; one test literal |
| `clippy::manual_assert` | pedantic | 1 | now | `assert!` |
| `clippy::many_single_char_names` | pedantic | 1 | now | one `#[expect]`: the Easter algorithm uses the published names |
| `clippy::similar_names` | pedantic | 1 | now | renamed |
| `clippy::stable_sort_primitive` | pedantic | 1 | now | `sort_unstable` on `&str` |
| `clippy::undocumented_unsafe_blocks` | restriction | 1 | now | SAFETY comments (Windows) |
| `clippy::unnested_or_patterns` | pedantic | 1 | now | `cargo clippy --fix` |
| `clippy::use_self` | nursery | 1 | drop | nursery; one site |
| `clippy::used_underscore_binding` | pedantic | 1 | now | renamed |
| `clippy::useless_let_if_seq` | nursery | 1 | drop | nursery; the one site reads better as written |
| `clippy::unwrap_used` | restriction | 380 (run) | rebuild theme `panics` | most in tests; `clippy.toml` allows tests, the rest needs error handling |
| `clippy::expect_used` | restriction | 113 (run) | rebuild theme `panics` | as `unwrap_used` |
| `clippy::panic` | restriction | 5 (run) | rebuild theme `panics` | 3 outside tests |
| `clippy::string_slice` | restriction | 7 (run) | rebuild theme `panics` | 2 outside tests |
| `clippy::let_underscore_must_use` | restriction | 178 (run) | rebuild theme `errors` | each non-test site needs a decision on the discarded result |
| `clippy::let_underscore_untyped` | restriction | 179 (run) | drop | adds little once `let_underscore_must_use` is on |
| `clippy::print_stdout` | restriction | 38 (run) | rebuild theme `errors` (done) | all in tests, which `allow-print-in-tests` covers |
| `clippy::print_stderr` | restriction | 14 (run) | rebuild theme `errors` (done) | the non-test sites log through `tracing` (ADR-0004) |
| `unreachable_pub` | rustc | 12 (run) | rebuild theme `structure` | narrow `lib.rs` exports first |
| `clippy::allow_attributes` | restriction | 4 (run) | now (deny) | same 4 sites as above |
| `unsafe_code` | rustc | 1 (run) | now | one `#[expect]` on the Windows tray message pump |
| `clippy::multiple_unsafe_ops_per_block` | restriction | 1 (run) | now | one unsafe block per call (Windows) |
| `clippy::module_name_repetitions` | restriction | 14 (run) | drop | names like `stats::StatsMsg` are clear; off by default |
| `clippy::arithmetic_side_effects` | restriction | 129 (run) | drop | hours are `f64`, integers are small counters |
| `clippy::future_not_send` | nursery | 0 | drop | iced tasks are `Send`-bound already |

`(run)`: counted by the extra run, not in the baseline file.

**now (0 hits)**, switched on by name: `ambiguous_negative_literals`,
`redundant_lifetimes`, `trivial_numeric_casts`, `unused_lifetimes` (rustc);
`as_pointer_underscore`, `deref_by_slicing`, `disallowed_script_idents`,
`empty_drop`, `empty_enum_variants_with_brackets`, `empty_structs_with_brackets`,
`fn_to_numeric_cast_any`, `redundant_type_annotations`, `renamed_function_params`,
`semicolon_outside_block`, `unnecessary_safety_comment`, `unnecessary_safety_doc`,
`unneeded_field_pattern`, `unused_result_ok`, `dbg_macro`, `todo`, `unimplemented`,
`mem_forget` (clippy). Every other lint of the
seven groups has 0 hits and is on through its group, among them
`too_many_arguments` (its 2 sites carry `#[expect]`), `fn_params_excessive_bools`,
`large_futures`, `large_enum_variant`, `await_holding_lock`, `ptr_arg`,
`wrong_self_convention` and `new_ret_no_self`.

`unused_dependencies` (cargo) is **rebuild theme `ci-hardening`**, not `now`: cargo
1.100.1 does not implement it on stable, so an unused dependency gives no warning
(checked with an unused `itoa`). The `[lints.cargo]` entry stays, inert and marked
so in `Cargo.toml`; the theme adds cargo-machete or cargo-shear to CI (rule EHDEP-03).

Not decided here: `clippy.toml` settings (test allowances, `disallowed-methods`,
the clock rule) come with the next task as an amendment;
`missing_lints_inheritance` (cargo) matters only once there is a workspace.

### Consequences

* Good, because every lint finding is either fixed, owned by a named theme, or dropped with a reason.
* Good, because `#[expect]` with a reason is the only way to suppress, so stale suppressions show up as warnings.
* Bad, because the rebuild themes keep about 950 findings (most of them `unwrap_used` and `expect_used` in tests) outside the gate until their branches land.
* Bad, because pedantic lints added by a future toolchain can turn the build red and need a decision then.

### Confirmation

`cargo clippy --all-targets` and `cargo clippy --all-targets --target x86_64-pc-windows-gnu`
report no warnings; `cargo build --all-targets` on both targets is warning-free;
`cargo test` lists 417 tests. A rebuild-theme branch removes its rows' `allow`
lines from `Cargo.toml` in the commit that makes them clean.

## More Information

Sources: Microsoft Pragmatic Rust Guidelines, M-STATIC-VERIFICATION and
M-LINT-OVERRIDE-EXPECT (`https://microsoft.github.io/rust-guidelines/`, generated
2026-11-30); clippy 0.1.100 lint list; the rust stack research for agent-buenzli
(2026-12-16). Baseline: [quality baseline](../quality/baseline-2026-12-16.md).
Profile: `Cargo.toml`, tables `[lints.rust]`, `[lints.clippy]`, `[lints.cargo]`.
Revisit if a rebuild theme finds a lint's fix changes behaviour, or the owner
moves easy_harvest to the library variant.

## Amendment 1 (2026-12-16): `clippy.toml`

Adds the `clippy.toml` decisions that the section above left open, two
rebuild themes, and the `#[expect]` sites that need a theme to own them.
Same rules as above: an entry is on only if it gives 0 warnings on both
targets today; otherwise it is a rebuild-theme row.

### Settings that are on

* `allow-unwrap-in-tests`, `allow-expect-in-tests`, `allow-panic-in-tests`,
  `allow-indexing-slicing-in-tests`, `allow-print-in-tests` = `true`. The
  lints they relax are rebuild themes (`panics`, `errors`); with these keys
  each theme only has to clean non-test code.
* `doc-valid-idents = ["OneDrive", ".."]`: a product name, not code; `..`
  keeps clippy's default list. The three doc sites lost their backticks.
* `disallowed-methods`, every entry with a `reason` and, where there is one,
  a `replacement`. Each entry was checked to fire on a probe call; 0 sites today.

| Entry (`disallowed-methods`) | Sites today | Reason |
|---|---:|---|
| `std::boxed::Box::leak`, `std::vec::Vec::leak`, `std::string::String::leak` | 0 | memory held for the life of a tray process; use a `static` or `LazyLock` |
| `reqwest::ClientBuilder::danger_accept_invalid_certs`, `…::danger_accept_invalid_hostnames`, `…::tls_danger_accept_invalid_certs`, `…::tls_danger_accept_invalid_hostnames` | 0 | TLS verification stays on |
| `reqwest::get`, `reqwest::Client::new` | 0 | reqwest has no timeout by default; build clients with `Client::builder()` and timeouts |
| `tokio::runtime::Handle::block_on`, `futures::executor::block_on` | 0 | iced owns the runtime; futures run through `Task` or a `Subscription` |

Not listed: `tokio::runtime::Runtime::block_on`. `#[tokio::test]` expands to
it, so the entry fired 18 times in `tests/harvest_api.rs`, and clippy cannot
exempt macro-generated test code from a `disallowed-methods` entry. The two
paths above cover the calls app code would make.

Not listed: `reqwest::Client::default`. It builds the same timeout-less
client as `Client::new`, but it is a `Default` trait method, and clippy
0.1.100 does not resolve the path (`does not refer to a reachable
function`, checked with the probe). Review covers it (rule EHSEC-09).

No `disallowed-types` entry and no threshold change: the research found no
type to ban crate-wide, and the clippy defaults for `too-many-lines-threshold`
and `too-many-arguments-threshold` stay.

### Scope limit

`clippy.toml` applies to the whole crate. clippy cannot scope a
`disallowed-methods` entry to one module or to non-test code, so a ban meant
for domain modules only cannot be expressed while easy_harvest is one crate.
After the crate split, a per-crate `clippy.toml` in the core crate carries
such bans (a per-crate file replaces the root one; shared keys are copied).

### New rebuild themes

| Theme | Scope |
|---|---|
| `clock` | domain logic takes "today" or "now" as a parameter; only `update`, `Task` futures and subscriptions read the clock; migrate off chrono (RUSTSEC-2026-0543, unmaintained) to a maintained date/time crate and remove the `deny.toml` advisory ignore |
| `async` | no `std::thread::sleep` or polling loops on the runtime or in the tray thread; blocking calls inside futures go through `spawn_blocking` |

### Decision rows

| Lint | Group | Baseline count | Decision (now / rebuild theme <name> / drop) | Reason |
|---|---|---:|---|---|
| `clippy::disallowed_methods`: `chrono::Local::now`, `chrono::Utc::now`, `std::time::SystemTime::now` | style (config) | 61 (count) | rebuild theme `clock` (done) | 43 non-test calls (`src/app` 28, `src/ui` 10, `src/state` 5; the domain modules `src/state`, `stats.rs`, `unsubmitted.rs` have 5 of them) and 18 in tests; a crate-wide ban would flag all 61. The theme passes the time in, then bans the reads in the core crate's `clippy.toml` and marks shell reads with `#[expect]`. `Instant::now` (2 non-test) is decided with it |
| `clippy::disallowed_methods`: `std::thread::sleep` | style (config) | 2 (count) | rebuild theme `async` (done) | both in the tray thread's polling loop; the theme replaces the loop with a blocking channel, then bans the call |
| `clippy::too_many_arguments` | complexity | 2 (`#[expect]`) | rebuild theme `structure` | `year_balance_and_holidays` (`src/app/tasks.rs`) and `year_to_date_balance` (`src/stats.rs`) take a parameter struct; the lint is on, the theme removes the two `#[expect]` |
| `dead_code` | rustc | 2 (`#[expect]`) | rebuild theme `structure` | the two unused fields of `LegacyProjectBudget` (`src/state/project_budgets.rs`) are deleted; serde ignores unknown fields there (no `deny_unknown_fields`), so old files still load |
| `clippy::mod_module_files` | restriction | 4 (`mod.rs` files: `src/app`, `src/harvest`, `src/state`, `src/ui`) | rebuild theme `structure` (done: 2174b70) | one layout per crate, `foo.rs` plus `foo/` (rule EHDESIGN-16); the theme renames the four files at the crate split, then switches the lint on |

`(count)`: call sites counted with `rg` on 2026-12-16, not clippy findings;
"non-test" excludes `tests/`, `*/tests.rs` and `#[cfg(test)]` items.

### Rule files

The rule files in `.claude/rules/rust-*.md` name these lints and themes in
their `*(check: …)*` and `*(planned check: … (theme <name>))*` annotations; a
theme branch that switches a lint on turns the matching `planned check` into
`check`.

## Amendment 2 (2026-12-16): owners of the planned checks

Every `*(planned check: …)*` in `.claude/rules/rust-*.md` names a theme. The
lint rows above own the clippy ones; this table owns the checks that are not a
lint in `Cargo.toml`. Crate-split checks go to `structure`, CI and tooling
checks to `ci-hardening` (defined in the theme table above).

| Rule | Planned check | Theme |
|---|---|---|
| EHDEP-03 | cargo-machete or cargo-shear in CI | `ci-hardening` |
| EHDEP-08 | `cargo deny check bans` with `openssl-sys` and `native-tls` | `ci-hardening` |
| EHDEP-09 | a test over `.github/workflows` (`--locked` on every cargo step) | `ci-hardening` |
| EHDEP-13 | zizmor `artipacked` | `ci-hardening` |
| EHDEP-14, EHDEP-18 | zizmor `excessive-permissions` | `ci-hardening` |
| RSDEP-07 | `cargo::missing_lints_inheritance` | `structure` (done: dd8d4fe, fatal under `CARGO_BUILD_WARNINGS=deny`) |
| EHDESIGN-02 | a test over `use crate::` paths, then cargo | `structure` (done: Task 33, `tests/layering.rs`, commit 49c193a; the test removed at the end of the crate split, 96bafba, cargo checks the crate edges) |
| EHDESIGN-03 | `cargo tree -p <core crate> -e normal` | `structure` |
| EHDESIGN-04 | `clippy::disallowed_methods` in the core crate's `clippy.toml` | `structure` |
| EHDESIGN-05 | `cargo tree -p <core crate> -e dev` | `structure` |
| EHDESIGN-15 | a line-count test over `src/` | `structure` |

Enforced now, so annotated `check`: EHDEP-06 and RSDEP-02 (`cargo deny check`,
CI job `deny` and `scripts/quality-gate.sh`), EHDEP-12 (`cargo fmt --check`,
CI job `linux` and the gate script).
Theme `ci-hardening` turned EHDEP-03, EHDEP-08, EHDEP-09, EHDEP-13 and EHDEP-14 into checks and EHDEP-18 into
check plus review; see the theme log.

## Amendment 3 (2026-12-16): theme log

Each rebuild theme branch appends one row per lint it switches on: sites
fixed, `#[expect]` attributes added (+) or removed (-), and the commit that
did it. The first row reverses a drop. The Commit column names the commit that fixed the
sites (for `numerics` c1020d9); the commit that switches the lint on follows it.

| Theme | Lint | Sites fixed | #[expect] ± | Commit |
|---|---|---|---|---|
| `match-same-arms` | `clippy::match_same_arms` | 0 | +2 | 6064af9 |
| `numerics` | `clippy::cast_possible_truncation` | 22 | 0 | c1020d9 |
| `numerics` | `clippy::cast_possible_wrap` | 1 | 0 | c1020d9 |
| `numerics` | `clippy::cast_precision_loss` | 6 | 0 | c1020d9 |
| `numerics` | `clippy::cast_sign_loss` | 9 | 0 | c1020d9 |
| `numerics` | `clippy::float_cmp` | 3 | 0 | c1020d9 |
| `api-shape` | `clippy::needless_pass_by_value` | 2 | +1 | ed97e42 |
| `ci-hardening` | unused dependencies: `cargo shear` (EHDEP-03) | 0 | 0 | 74b3e53 |
| `docs` | `clippy::missing_errors_doc` | 43 | 0 | `fc2e71f` |
| `panics` | `clippy::unwrap_used` | 2 | 0 | d1ad600 |
| `panics` | `clippy::expect_used` | 21 | 0 | d1ad600 |
| `panics` | `clippy::panic` | 2 | 0 | d1ad600 |
| `panics` | `clippy::string_slice` | 7 | 0 | d1ad600 |
| `panics` | `clippy::indexing_slicing` | 5 | 0 | d1ad600 |
| `panics` | `clippy::missing_panics_doc` | 6 | 0 | d1ad600 |
| `errors` | `clippy::let_underscore_must_use` | 21 Linux / 19 Windows → 0 | +15 | 8d713fd |
| `errors` | `clippy::let_underscore_must_use` (tray menu discards folded into one helper) | 14 → 6 | -8 | 3da19a7 |
| `errors` | `clippy::map_err_ignore` | 2 Linux / 2 Windows → 0 | 0 | f55b746 |
| `errors` | `clippy::print_stderr` | 8 Linux / 8 Windows → 0 | 0 | 5b545c2 |
| `errors` | `clippy::print_stdout` | 0 Linux / 0 Windows → 0 | 0 | 5b545c2 |
| `clock` | `clippy::disallowed_methods` (`chrono::Local::now`, `chrono::Utc::now`, `std::time::SystemTime::now`) | 43 non-test calls → 1 | +1 | 0739f7b |
| `clock` | `clippy::disallowed_methods` paths after the swap to jiff (`jiff::Timestamp::now`, `jiff::ZonedDateTime::now`, `std::time::SystemTime::now`); chrono and the `RUSTSEC-2026-0543` ignore removed | 1 → 1 | 0 | 96a898e |
| `async` | `clippy::disallowed_methods` (`std::thread::sleep`) | 2 → 0 | 0 | 0cab6bb |
| `structure` | `clippy::too_many_lines` | 26 (18 in 69ac492..3792a8f, 8 in 6a34ae4..d9bac9a) → 0 | 0 | `dfb66f5` |
| `structure` | `unreachable_pub` | 10 Linux / 9 Windows → 0 | 0 | bb65d10 |
| `structure` | `dead_code` (unused `LegacyProjectBudget` fields) | 2 → 0 | -2 | edf4073 |
| `structure` | `clippy::too_many_arguments` (parameter structs) | 2 → 0 | -2 | edf4073 |
| `structure` | `clippy::struct_excessive_bools` (`EasyHarvest`, `SettingsFormState` grouped; `TimeEntry` mirrors the Harvest API) | 3 Linux / 3 Windows → 0 | +1 | 9fc4fec |
| `structure` | `clippy::mod_module_files` (`src/app/mod.rs`, `src/ui/mod.rs` renamed; the other two went with the crate split) | 2 → 0 | 0 | 2174b70 |
| `structure` | cargo lints fatal: `CARGO_BUILD_WARNINGS=deny` on the clippy steps (`cargo::missing_lints_inheritance`, `cargo::unused_dependencies`) | 0 | 0 | dd8d4fe |

`ci-hardening`, unused dependencies: cargo-machete 0.10.1 (published 2026-11-16) and
cargo-shear 1.14.1 (published 2026-11-13) both report nothing on the current tree, so neither
raises a false alarm on the target-specific dependencies (`gtk`, `winreg`, `windows-sys`,
`tray-icon`) or the build dependency `winresource`. They differ when a dependency is really
unused: with an unused crate added to the plain, the Linux-only and the build dependencies,
cargo-machete reported only the plain one, cargo-shear all three. cargo-shear is the check
(gate step and CI job `linux`, `--locked --deny-warnings`).

`structure`, cargo lints (2026-12-17): the Decisions paragraph above calls
`unused_dependencies` unimplemented on cargo 1.100.1. It is implemented: a planted unused
`dirs` in a member, and a planted `sha2` in the platform crate's Linux and Windows target
tables, were reported. A planted `tokio`, already reached through `reqwest`, was not; the
unused `itoa` of the first check is likely the same case. Cargo's warnings do not fail
`-D warnings`, which reaches rustc and clippy only, so a member without
`[lints] workspace = true` passed the gate with a `missing_lints_inheritance` warning.
`CARGO_BUILD_WARNINGS=deny` on every clippy step (gate, CI jobs `linux`, `windows` and `macos`) makes
both lints fail them; cargo-shear stays the full unused-dependency check.

`structure`, warnings (2026-12-26): `CARGO_BUILD_WARNINGS=deny` stands alone now, without
`-- -D warnings` and `RUSTDOCFLAGS`, and also on the test and doc steps. Checked on cargo 1.100.1: a
planted broken doc link and a planted unused variable in a test each end with exit code 101.

`clock`, `Instant::now`: decided in ADR-0005, not banned. It reads the monotonic clock and
only measures elapsed time (the debug startup timing, the unsubmitted-check interval), so it cannot
mix two dates the way a wall-clock read can.

`async`: the tray thread blocks in its platform event wait (GTK `main_iteration_do(true)`,
Win32 `GetMessageW`) and is woken for commands, the tray subscription awaits a tokio channel
without a timed wake-up, and the project cache file I/O inside the assignments task runs
through `spawn_blocking`. Then `std::thread::sleep` is banned crate-wide; the Harvest client's
`Retry-After` wait is a `tokio::time::sleep` and stays.

`structure`, thresholds (2026-12-24): `excessive-nesting-threshold = 6`, the deepest block of
that day, switches `clippy::excessive_nesting` on in both `clippy.toml`. Lower limits for lines,
arguments and `bool`s break today's code, so they are counted by `tests/structure` against
`structure-budget.txt`, by clippy's own rules, and become `clippy.toml` settings when the count
is 0. The amendment above kept the defaults for lines and arguments; this replaces that sentence.

Playbook 0.8.0 (2026-12-26): `use_self` and `exit` are on, `unsafe_code` and the group `correctness`
are `deny`. `avoid-breaking-exported-api = false` in both `clippy.toml`, because no crate here has
callers outside the workspace; it showed one place, `UpdateChannel::is_stable`, whose reference
serde asks for. Banned too: `reqwest::Response::bytes`, `text` and `json`, which read a body without
a limit, and `tokio::sync::mpsc::unbounded_channel`. The tray keeps one such channel with an
`#[expect]`: its thread runs the system's message loop and may not wait for room.
