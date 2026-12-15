---
name: refactor-split
description: Use when moving code between files or modules in Paneltrail (splitting a large file such as src/app, extracting a group of methods or helpers, renaming modules). Keeps every move verbatim, small, checked and tightly scoped.
---

# Refactoring by moving code

Moving code and changing code are separate jobs. A refactor that moves code must leave the
program doing exactly what it did before, so a reviewer can trust the diff without reading
every line again.

## The four rules

1. **Move verbatim first.** Cut and paste functions, types and their doc comments exactly as
   they are. No renames, no reformatting beyond what `cargo fmt` does, no "while I'm here"
   fixes, no new logic. If something should change, note it and do it in a later, separate
   commit.
2. **One logical group at a time.** Extract one feature's worth of code (about 200 to 400
   lines) per step, and commit each step on its own, so any step can be reverted alone.
3. **Check after every single extraction.** Run `cargo check --all-targets` right after each
   move, before touching the next group. Fix only what the move broke (imports, visibility).
4. **Keep visibility tight.** A moved item gets `pub(super)` only if something outside its new
   file uses it, and `pub(crate)` only if something outside its parent module does. Never
   plain `pub` for the sake of a move. Struct fields stay private unless a sibling reads them.

## How a step looks

1. Pick the group and the file it goes to. Name files after the feature they hold, not after
   a crate module they would shadow (`app::pinboard`, not `app::pins`, since `crate::pins` is
   imported).
2. Move the items with their doc comments and `#[cfg(...)]` attributes. Methods of the app
   struct go into an `impl CbzApp { ... }` block in the new file; Rust allows the impl of one
   type to be spread over several files of the same module.
3. Write explicit imports at the top of the new file (`use crate::...` for crate items,
   `use super::...` for items of `src/app/mod.rs`). No `use super::*` outside tests.
4. `cargo fmt`, then `cargo check --all-targets`. Remove imports that became unused.
5. Make sure nothing but the move happened: the lines removed from the old file and added to
   the new one should be the same, apart from imports, file headers, `pub(super)` and lines
   that `cargo fmt` rewrapped because of it.
6. Commit with a message that says what moved and where, for example
   "Move the pinboard methods out of app/mod.rs".

## Before opening a pull request

- `cargo test` and `cargo clippy --all-targets` pass, with no clippy warning that was not there
  before the refactor.
- Build every feature combination CI builds: the default features (`onnx`, `llama`, `online`)
  and `--no-default-features --features onnx,llama` (the Store build), and check
  `--no-default-features` too, so optional features stay behind their `#[cfg(feature = ...)]`.
- Files stay under about 600 lines. A function longer than about 80 lines is split in its own
  commit after the moves, never during one.
- Behavior changes, renames and restructuring (sub-structs, an action enum) go in their own
  pull request after the moves have landed.

## Useful tools

- `cargo clippy -- -W clippy::too_many_lines -W clippy::cognitive_complexity` ranks the
  longest and most tangled functions, to choose what to split next.
- `cargo modules structure` (from `cargo install cargo-modules`) shows the module tree, to
  catch orphaned helpers and cycles.
- rust-analyzer's "Move item to file" code action moves an item and fixes its imports.

New files start with the line
`// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.`
when their code comes from a file that carried it.
