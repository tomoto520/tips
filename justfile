# Tips developer recipes.
# Plain `cargo run` now works on Windows: .cargo/config.toml points
# RC_x86_64-pc-windows-msvc at scripts/win-rc-launcher.cmd, which locates
# VS Build Tools + Windows SDK and runs the x64 rc.exe automatically.
# The windows recipes below remain for explicit preflight / environment setup.
# See scripts/windows-env.ps1, scripts/windows-doctor.ps1 and docs/CROSS-PLATFORM.md.

# Run tips-app on Windows (debug build); extra args are appended to cargo.
run-windows *ARGS:
    powershell -NoProfile -ExecutionPolicy Bypass -File scripts/windows-dev.ps1 cargo run -p tips-app {{ARGS}}

# Build tips-app on Windows; pass e.g. `just build-windows --release`.
build-windows *ARGS:
    powershell -NoProfile -ExecutionPolicy Bypass -File scripts/windows-dev.ps1 cargo build -p tips-app {{ARGS}}

# Run the Windows environment preflight only (checks VS Build Tools + x64 rc.exe).
check-windows:
    powershell -NoProfile -ExecutionPolicy Bypass -File scripts/windows-dev.ps1 --check-only

# Run workspace tests on Windows inside the VS x64 environment.
test-windows *ARGS:
    powershell -NoProfile -ExecutionPolicy Bypass -File scripts/windows-dev.ps1 cargo test --workspace {{ARGS}}

# Diagnose Windows rc.exe/VS/SDK and simulate gpui.rc compilation (rc path, INCLUDE, command, stderr).
doctor-windows:
    powershell -NoProfile -ExecutionPolicy Bypass -File scripts/windows-doctor.ps1
