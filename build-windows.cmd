@echo off
setlocal
cd /d "%~dp0"
if not defined CARGO_TARGET_DIR set "CARGO_TARGET_DIR=%CD%\target"
cargo test --locked --manifest-path core\Cargo.toml || exit /b 1
cargo build --release --locked || exit /b 1
if not exist dist mkdir dist
copy /y "%CARGO_TARGET_DIR%\release\campfire.exe" dist\Campfire.exe || exit /b 1
set "BUILD_VERSION="
for /f "usebackq delims=" %%v in (`dist\Campfire.exe --version`) do set "BUILD_VERSION=%%v"
if not defined BUILD_VERSION (
    echo Failed to determine Campfire build version. 1>&2
    exit /b 1
)
echo Built dist\Campfire.exe ^(%BUILD_VERSION%^)
set "ARCHIVE_PATH=%CAMPFIRE_ARCHIVE_PATH%"
if not defined ARCHIVE_PATH (
    for /f "usebackq delims=" %%a in (`powershell -NoProfile -Command "if ($env:BUILD_VERSION -match '^[0-9]+\.[0-9]+\.[0-9]+-dev([.+].*)?$') { 'dist\Campfire-' + $env:BUILD_VERSION + '-Windows-x64.zip' }"`) do set "ARCHIVE_PATH=%%a"
)
if defined ARCHIVE_PATH (
    powershell -NoProfile -Command "$dir = Split-Path -Parent $env:ARCHIVE_PATH; if ($dir) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }; Compress-Archive -Force -Path 'dist\Campfire.exe','LICENSE','THIRD_PARTY_NOTICES.txt' -DestinationPath $env:ARCHIVE_PATH" || exit /b 1
    echo Packaged %ARCHIVE_PATH%
)
