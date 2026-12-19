# Tips developer recipes.
# Windows recipes initialize the VS 2022 x64 environment (vswhere -> vcvars64.bat)
# and verify that rc.exe resolves to the x64 Windows SDK before running cargo.
# See scripts/windows-dev.ps1 and docs/CROSS-PLATFORM.md.

# Run tips-app on Windows (debug build); extra args are appended to cargo.
run-windows *ARGS:
    powershell -NoProfile -ExecutionPolicy Bypass -File scripts/windows-dev.ps1 cargo run -p tips-app {{ARGS}}

# Build tips-app on Windows; pass e.g. `just build-windows --release`.
build-windows *ARGS:
    powershell -NoProfile -ExecutionPolicy Bypass -File scripts/windows-dev.ps1 cargo build -p tips-app {{ARGS}}

# Run the Windows environment preflight only (checks VS 2022 + x64 rc.exe).
check-windows:
    powershell -NoProfile -ExecutionPolicy Bypass -File scripts/windows-dev.ps1 --check-only

# Run workspace tests on Windows inside the VS 2022 x64 environment.
test-windows *ARGS:
    powershell -NoProfile -ExecutionPolicy Bypass -File scripts/windows-dev.ps1 cargo test --workspace {{ARGS}}
