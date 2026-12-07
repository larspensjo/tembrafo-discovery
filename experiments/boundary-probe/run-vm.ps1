# Boots build\esp\EFI\BOOT\BOOTX64.EFI in QEMU with WHPX and saves the serial
# output. Run from this directory after build.ps1. The VM has 2 vCPUs and
# 256 MB, no network, and only build\esp as a read-only FAT drive; it exits
# by itself through isa-debug-exit and is killed after $TimeoutSec.
param(
    [string]$Out = 'build\vm-serial.txt',
    [string]$Cpu = 'host',
    [string]$Accel = 'whpx',
    [int]$TimeoutSec = 180
)
$ErrorActionPreference = 'Stop'
$qemuDir = 'C:\Program Files\qemu'
Copy-Item "$qemuDir\share\edk2-i386-vars.fd" build\vars.fd -Force
Set-ItemProperty build\vars.fd -Name IsReadOnly -Value $false
$qemuArgs = @(
    '-accel', $Accel, '-machine', 'q35', '-cpu', $Cpu, '-smp', '2', '-m', '256',
    '-drive', "if=pflash,format=raw,unit=0,readonly=on,file=$qemuDir\share\edk2-x86_64-code.fd",
    '-drive', 'if=pflash,format=raw,unit=1,file=build\vars.fd',
    # The AHCI disk refuses read-only drives; virtio-blk accepts them.
    '-drive', 'if=none,id=esp,format=raw,readonly=on,file=fat:build\esp',
    '-device', 'virtio-blk-pci,drive=esp',
    '-nic', 'none', '-display', 'none', '-no-reboot',
    '-serial', "file:$Out",
    '-device', 'isa-debug-exit,iobase=0xf4,iosize=0x04'
)
# Start-Process joins its arguments with spaces, so quote the ones with spaces.
$quoted = $qemuArgs | ForEach-Object { if ($_ -match ' ') { '"' + $_ + '"' } else { $_ } }
$p = Start-Process -FilePath "$qemuDir\qemu-system-x86_64.exe" -ArgumentList $quoted `
    -NoNewWindow -PassThru -RedirectStandardError build\vm-stderr.txt
$null = $p.Handle  # keeps the exit code readable after the process ends
$timedOut = -not $p.WaitForExit($TimeoutSec * 1000)
if ($timedOut) {
    $p.Kill()
    $p.WaitForExit()  # the kill is asynchronous; wait until QEMU is gone
}
Get-Content build\vm-stderr.txt -ErrorAction SilentlyContinue
# isa-debug-exit: QEMU exits with (code << 1) | 1. The probe writes 0x10
# after a complete run (33) and 0x11 after an incomplete one (35); 7 and 9
# mean an exception or a panic in the probe.
if ($timedOut) {
    Write-Output "FAILED: killed after $TimeoutSec s"
    exit 1
}
if ($p.ExitCode -ne 33) {
    $what = switch ($p.ExitCode) { 35 { 'incomplete run' } 7 { 'exception' } 9 { 'panic' } default { 'unexpected exit' } }
    Write-Output "FAILED: qemu exit code $($p.ExitCode) ($what)"
    exit 1
}
Write-Output "qemu exit code 33 (complete run)"
exit 0
