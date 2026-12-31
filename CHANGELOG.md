# Changelog

All notable changes to **VERIDEX** (*Executive Business Card & Relationship Index*) will be documented in this file.
Versioning follows `Major.Minor.Patch` (`메이저.마이너.그외사항`) starting at `0.0.1`.

## [0.0.1] - 2026-12-31
### Added
- Isolated Rust virtual environment (`rust-toolchain.toml`, `.cargo/config.toml`, `scripts/activate-rust-env.ps1`, `scripts/cargo-env.ps1`).
- Cargo Workspace with 4 decoupled crates: `veridex-core`, `veridex-vision`, `veridex-sync`, `veridex-pc`.
- Windows Korean typography loader (`Regular`, genuine `Bold`, and `ExtraBold` font families).
- Executive Light Ivory & Dark Obsidian theme system for `eframe`/`egui`.
- Bootstrap desktop GUI window displaying `VERIDEX v0.0.1` and automated GPU smoke exit support (`VERIDEX_AUTO_EXIT_MS`).
- Initialized GitHub repository `hwangsy0012/VERIDEX`.
