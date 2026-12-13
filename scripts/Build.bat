@echo off
rem Builds the release executable into %CARGO_TARGET_DIR%\release (or .\target\release).
cargo build --release --locked -p wavekeys
