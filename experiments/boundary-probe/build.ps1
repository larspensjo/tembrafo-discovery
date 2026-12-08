# Builds the boundary probe and its native cross-check with single-file rustc.
# Every rustc call prints the host's free memory first. Since 2026-12-07 the
# owner wants builds to run even when memory is short ("It is fine if
# applications are paged"), so a low figure is reported, not refused.
# Run from this directory:
#   .\build.ps1            # all three
#   .\build.ps1 -Only uefi # or native, or check (host-target object, no link),
#                          # or ucode (parser and handover tests, then ucode_tool)
param([ValidateSet('all', 'uefi', 'native', 'check', 'ucode')][string]$Only = 'all')

function Invoke-GuardedRustc {
    $freeMb = [int]((Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory / 1024)
    Write-Output "rustc: $freeMb MB free"
    rustc @args
    if ($LASTEXITCODE -ne 0) { throw "rustc failed with exit code $LASTEXITCODE" }
}

$ErrorActionPreference = 'Stop'
$opt = '--edition', '2024', '-C', 'opt-level=3', '-C', 'panic=abort', '-D', 'warnings'
New-Item -ItemType Directory -Force build, build\esp\EFI\BOOT | Out-Null

if ($Only -eq 'check') {
    # Type-checks and assembles probe.rs for the host target, without linking.
    Invoke-GuardedRustc @opt --crate-type lib --emit obj probe.rs -o build\probe_check.o
}
if ($Only -in 'all', 'uefi') {
    Invoke-GuardedRustc @opt --target x86_64-unknown-uefi probe.rs -o build\esp\EFI\BOOT\BOOTX64.EFI
}
if ($Only -in 'all', 'native') {
    Invoke-GuardedRustc --edition 2024 -C opt-level=3 -D warnings native.rs -o build\native.exe
}
if ($Only -in 'all', 'ucode') {
    # The microcode parser's tests run before its tool is built.
    Invoke-GuardedRustc --edition 2024 -D warnings --test ucode_test.rs -o build\ucode_test.exe
    .\build\ucode_test.exe
    if ($LASTEXITCODE -ne 0) { throw "ucode_test failed" }
    Invoke-GuardedRustc --edition 2024 -D warnings --test handover_test.rs -o build\handover_test.exe
    .\build\handover_test.exe
    if ($LASTEXITCODE -ne 0) { throw "handover_test failed" }
    Invoke-GuardedRustc --edition 2024 -C opt-level=3 -D warnings ucode_tool.rs -o build\ucode_tool.exe
}
