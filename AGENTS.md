# Repository Guidelines

## Project structure

- `rust/src/` contains the Windows desktop pet and the Codex hook sender. Start in `motion.rs` for session-to-animation transitions, `pack.rs` for animation pack loading, and `native/` for window rendering and input.
- `python/` contains the local event receiver and Codex activity observers. The classic desktop client lives in `python/desktop/`. The USB lamp runs the CircuitPython code in `firmware/`.
- `assets/packs/` holds shipped animation manifests and sprite atlases. Register each new built-in pack in `assets/packs/catalog.txt`. Keep editable artwork in `assets/source/` and storyboards or visual references in `assets/design/`.

## Build and run

On Windows x64, install the Rust MSVC toolchain, Windows SDK, and x64 C++ linker. Run these commands from `rust/`.

| Command | Purpose |
| --- | --- |
| `cargo build --locked` | Build the desktop executable and hook sender. |
| `cargo run --locked -- --demo` | Preview animations offline using simulated events. |
| `cargo run --locked` | Follow live Codex sessions through the local receiver. |

## Coding style

Use four-space indentation in Rust and Python. Use `snake_case` for modules and functions and `UpperCamelCase` for types and classes. From `rust/`, run `cargo fmt --all -- --check` to verify formatting and `cargo clippy --locked --all-targets -- -D warnings` to lint the desktop package and its tests.

## Testing

From `rust/`, run `cargo test --locked` for unit tests and default integration tests. Put Rust unit tests beside the code and integration tests in `rust/tests/`. Name tests after observable behavior, such as `transparent_pixels_hit_another_process`. Cover session transitions with event sequences that exercise both entry and exit. For window hit-testing changes, run `cargo test --locked --test native_hit -- --ignored` on Windows.

From `python/`, run `python -m unittest discover -s tests` for receiver and hook changes. Name test modules `test_*.py` and test methods `test_*`.

Preview animation changes at desktop size and in slow motion across loop seams and transitions. For walking changes, check both facings on level, uphill and downhill routes, including turns. Check the boot silhouettes, their overlap and the position of each planted sole.

## Commits and pull requests

Write every commit message in English, including the subject and any body. This applies to merge and squash commits too. Use a short imperative subject, such as `Add a desktop action gallery`. Feature branches use `mxsm/<short-topic>` and target `main`.

Format every PR title as `[ISSUE #issue id] xxx`. Replace `issue id` with the linked GitHub issue number and `xxx` with a short English summary, for example `[ISSUE #5] Add a contributor guide`. When squash-merging, check that the generated commit body is also in English.

In the PR body, describe the change, list the checks you ran, and use `Closes #5` when the PR resolves that issue. Include a desktop screenshot for appearance changes or an animation preview for timing changes.
