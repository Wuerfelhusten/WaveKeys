@echo off
rem Checks formatting, lints and tests. "Verify.bat Full" also builds the release executable.
rem Build output goes to %CARGO_TARGET_DIR% when set, otherwise to .\target.
set MODE=%1
cargo fmt --all -- --check || exit /b 1
cargo clippy --workspace --all-targets --locked -- -D warnings || exit /b 1
cargo test --workspace --locked || exit /b 1
if /I "%MODE%"=="Full" cargo build --release --locked -p wavekeys || exit /b 1
