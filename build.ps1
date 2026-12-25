# Release build into app\OrjusHub.exe (needs Rust MSVC toolchain and VS Build Tools).
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot 'src-tauri')
cargo +stable-x86_64-pc-windows-msvc build -j 4 --release
if ($LASTEXITCODE) { exit $LASTEXITCODE }
$app = Join-Path $PSScriptRoot 'app'
New-Item -ItemType Directory -Force $app | Out-Null
Copy-Item 'target\release\orjus-hub.exe' (Join-Path $app 'OrjusHub.exe') -Force
"Done: $app\OrjusHub.exe"
