---
paths:
  - "docs/**/specs/*.md"
  - "docs/**/plans/*.md"
---
<!-- GENERATED v1 by core/scripts/fetch-rules; do not edit. Edit the playbook, or override paths in buenzli.toml. Sources, in order:
  agent-buenzli 27cb675705e9a66d6062b0411f4aee5398858a61 stacks/rust/rules/review.md
-->

<!-- stacks/rust/rules/review.md · loads on specs and plans; read it before a review (digest line 15) · what no tool reports, and the default lints nobody may switch off -->

# Review: what no tool reports

## Toolchain and versions

- **RS-10** A new crate takes `edition = "2024"` and builds on stable (no `#![feature]`, no `RUSTC_BOOTSTRAP`); an edition change runs `cargo fix --edition`, and its diff is read, doc tests and macros included.
- **RS-21** `env!("CARGO_PKG_VERSION")` gives the version of the crate it is written in; a member that reports the product's version inherits it (`version.workspace = true`) or takes it as a parameter.

## Input from outside

- **RS-11** SQL values are bind parameters (sqlx `.bind()`, `push_bind`; rusqlite `params![]`), never `format!`; `AssertSqlSafe` (sqlx 0.9) wraps only text built from constants.
- **RS-14** Where someone else can write below a folder (uploads, a shared folder), names are opened through `cap_std::fs::Dir`, not a checked path: a link can be swapped in between check and open.
- **RS-15** Archives are unpacked through the crate's checked path (`zip` `enclosed_name()` or `extract`, `tar` `unpack_in` or `Archive::unpack`), never to a path built from the entry name.
- **RS-16** Text from outside enters a pattern only through `regex::escape`; a pattern from outside is compiled only by `regex` with a small `size_limit`, never by a backtracking crate.
- **RS-17** A file is checked through the handle it was opened with (`File::metadata`), not by `Path::exists` or `fs::metadata` before the open.
- **RS-18** A map keyed by outside values keeps std's default hasher; a fast fixed-seed hasher is only for keys the program made.
- **RS-19** JSON from outside keeps serde_json's depth limit (no `disable_recursion_limit`), and a hand-written recursive parser has a depth limit of its own.

## Errors, numbers and run time

- **RS-09** A loop that polls (`try_recv`, a non-blocking event pump) blocks or sleeps in every pass that found nothing; prefer `recv` or `recv_timeout`.
- **RS-84** A message, a task or a drag names its item by key, never by its position in a list: the list can change before it is handled. *(test: change the list between sending and handling)*
- **RS-12** `map_err(|_| …)` drops the cause only when it says nothing more than the new error; else the new error keeps it in `source()`.
- **RS-13** An `as` between number types stands only where the range is visible in the function or the cut is meant; else `From` or `try_from`. `u64` to `f64` and float to integer have neither, so there the range check comes first.
- **RS-20** A `Drop` impl does not panic and does not block; clean-up that can fail, block or protect a secret has an explicit method (`close(self) -> Result<…>`).
- **RS-23** Long-running and library code calls neither `mem::forget` nor `Box::leak`; `'static` data lives in a `static` or a `LazyLock`. *(planned check: clippy disallowed_methods with both paths)*

## Types and signatures

- **RS-22** A `.clone()` has a reason other than a borrow error: first shorten the borrow, pass a reference or move the value; a cloned value that is changed leaves the original as it was. *(check: clippy redundant_clone, in part)*
- **RS-24** Give a file-system path the type `Path` or `PathBuf` and a time span `Duration`, never a `String` or a bare integer; a URL, an archive entry or a stored format keeps its own form.
- **RS-25** Replace two or more `bool` parameters of a function with enums that name the choice. *(check: clippy fn_params_excessive_bools, from four on)*
- **RS-26** Put no trait bound on a generic struct or enum that a derive or an `impl` block can carry: `struct Wrapper<T>`, not `struct Wrapper<T: Clone>`; exceptions: `?Sized`, an associated type, a `Drop` impl.

## Questions that cite a rule

- Does the diff add an inner `#![allow]` or `#![cfg_attr(test, allow(…))]` that is not one of the two test lints? (RS-03)
- Is any `Result` dropped as `_ = f()` or `drop(f())`, which no lint reports? (RSERR-03)
- Is any error replaced by a default? (RSERR-01, RSERR-02)
- For each new test: does it fail with the change reverted? (RSTEST-01)
- Is the reason of each new `#[expect]` true? (RS-01, RS-02)

## Reported by default: do not allow these

Clippy names stand without their prefix; rustc's `unsafe_op_in_unsafe_fn` is on from edition 2024.

- `too_many_arguments`: group into a parameter struct; from four optional inputs a builder with one `build()`.
- `ptr_arg`: take `&str`, `&[T]`, `&Path`.
- `from_over_into`, `infallible_try_from`: implement `From` or `TryFrom`, never `Into`.
- `new_without_default`, `new_ret_no_self`: `new` returns `Self` or `Result<Self, _>` and comes with `Default` when it takes nothing.
- `wrong_self_convention`, `should_implement_trait`, `self_named_constructors`: `as_`, `to_`, `into_` by cost; no `get_`.
- `needless_lifetimes`, rustc `mismatched_lifetime_syntaxes`: write `'_` or leave it out.
- `manual_async_fn`, rustc `async_fn_in_trait`: `async fn`; in a public trait `-> impl Future + Send`.
- `await_holding_lock`, `await_holding_refcell_ref`, `await_holding_invalid_type`: end the guard's scope before the `.await`.
- `declare_interior_mutable_const`, `borrow_interior_mutable_const`, `mutable_key_type`: a `static` instead of the `const`; no such type as a map key.
- the `perf` group, `large_enum_variant` among it: box the large variant; never allow the group.
- `missing_safety_doc`, rustc `unsafe_op_in_unsafe_fn`: `# Safety` docs and an inner `unsafe {}` block.
- `uninit_assumed_init`, `uninit_vec`, `mem_replace_with_uninit`, rustc `invalid_value`, `static_mut_refs`: `MaybeUninit` used properly; an atomic, a `Mutex` or a `OnceLock`.
- `assertions_on_constants`, `bool_assert_comparison`, `unit_cmp`, `eq_op`, `items_after_test_module`: fix or delete the test.
- `zombie_processes`, `let_underscore_future`, `unused_io_amount`, rustc `unused_must_use`: wait, await, or use the `_all` form.
- cargo `unused_dependencies`: remove it; cargo-shear finds the ones cargo misses in dev, build and target tables.
