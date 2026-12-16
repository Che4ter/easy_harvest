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
| `clippy::too_many_lines` | pedantic | 20 | rebuild theme `structure` | functions up to 658 lines; splitting them is refactoring |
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
| `clippy::map_err_ignore` | restriction | 2 | rebuild theme `errors` | the fix changes user-facing messages; part of the typed-error work |
| `clippy::match_same_arms` | pedantic | 2 | drop | unrelated messages in the central dispatcher that happen to share a body |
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
| `clippy::print_stdout` | restriction | 38 (run) | rebuild theme `errors` | needs a logging decision first |
| `clippy::print_stderr` | restriction | 14 (run) | rebuild theme `errors` | as `print_stdout` |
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
`mem_forget` (clippy); `unused_dependencies` (cargo). Every other lint of the
seven groups has 0 hits and is on through its group, among them
`too_many_arguments` (its 2 sites carry `#[expect]`), `fn_params_excessive_bools`,
`large_futures`, `large_enum_variant`, `await_holding_lock`, `ptr_arg`,
`wrong_self_convention` and `new_ret_no_self`.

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
