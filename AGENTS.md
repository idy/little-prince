# The Little Prince

A short 3D exploration game for Gizlet handhelds, in Rust + raylib: walk three tiny planets and fly to the next. Setup, controls, environment variables and key files are in [README.md](README.md).

## Commands

Run these from the repository root. `./scripts/dev.sh test` must pass before each commit. Also run `./scripts/dev.sh package` after changing the build, packaging, assets, or `gizlet.toml`.

| Command | Does |
| --- | --- |
| `./scripts/dev.sh run` | Runs the desktop game with keyboard and gamepad input; add `--release` for full speed |
| `./scripts/dev.sh build` | Builds the desktop executable with the committed `Cargo.lock` |
| `./scripts/dev.sh test` | Checks the world, collisions, meshes, saves, menus, achievements, text, replays' parser, input and the desktop input cases |
| `./scripts/dev.sh package` | Writes the Gizlet OS `.gzl` to `dist/`; needs zig and `GIZLET_RAYLIB_LIB` |
| `./scripts/dev.sh package TARGET...` | Writes the Windows or macOS `.gzl` packages declared in `gizlet.toml` to `dist/`, on a host that can build them |
| `./scripts/play-tests.sh [FILE...]` | Plays the button replays in `tests/scripts` on the desktop build and reports which failed |

Also keep `cargo clippy --all-targets` and `cargo fmt --check` clean, and run the replays after changing controls, the story or saves.

## Gizlet rules

- `gizlet.toml` describes the app for the Store and devices, as the [format specification](https://github.com/gizlet/gizlet/blob/main/docs/gizlet-toml.md) defines. Keep `id`, the package targets, and the save layout compatible with released versions.
- A changed `version` on `main` publishes a Store release through CI. Change it only for an agreed release.
- Design for the R36S: a 640×480 screen, every screen usable with the D-pad, A, and B, and keyboard equivalents on desktop. Confirm and back follow the Launcher's A/B setting in `GIZLET_SWAP_AB`.
- Read keys and controllers through `src/input_config.rs`, which applies the desktop Launchers' mapping in `GIZLET_INPUT_CONFIG` and disables `GIZLET_SWAP_AB` when it is set. Do not add key tables of its own. Update that file and `tests/desktop-input-*.json` from gizlet/skill's `assets/desktop-input/` rather than editing the rules here.
- Keep saves and app state under `GIZLET_SAVE_DIR`. Choose localized text from `GIZLET_LANG`: every string in `src/text.rs` has Chinese and English.
- Keep handheld-only code, such as the evdev reader, behind `cfg(all(target_os = "linux", feature = "gizlet-os"))`, and find assets beside the executable, so the Windows and macOS packages keep building.
- Mind the Mali-G31: every triangle costs fragment time. Measure with `LITTLEPRINCE_PROFILE=1` on a handheld before and after changing rendering, as the README's performance notes do.
- Ship only code and assets the project may redistribute. Record each third-party asset in `ASSETS.md` and keep the license notices of copied code.
- Keep `README.md` and this file current when commands, controls, structure, or rules change.

Checked against [gizlet/skill](https://github.com/gizlet/skill) at `38db82426d0129508fb32151a64cbdeeff1f14db`. Use its migration guide to adopt newer conventions.
