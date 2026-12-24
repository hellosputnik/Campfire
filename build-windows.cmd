@echo off
setlocal
cd /d "%~dp0"
set "CARGO_TARGET_DIR=%CD%\target"
cargo test --locked --manifest-path core\Cargo.toml || exit /b 1
cargo build --release --locked || exit /b 1
if not exist dist mkdir dist
copy /y target\release\campfire.exe dist\Campfire.exe || exit /b 1
echo Built dist\Campfire.exe
