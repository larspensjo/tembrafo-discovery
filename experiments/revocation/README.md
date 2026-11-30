# Buffer revocation (I13, R08)

Can Rust express the difference between a live CPU borrow and an outstanding
device request? On the [Windows workstation](../../environment.md) using
rustc 1.99.1, run from this directory in PowerShell:

```powershell
New-Item -ItemType Directory -Force build | Out-Null
rustc model.rs --out-dir build
.\build\model.exe
rustc --cfg invalid_borrow model.rs --out-dir build
rustc --cfg double_completion model.rs --out-dir build
```

The ordinary run exercises two outstanding requests, independent completions,
discard and rebuild. The two negative builds should report E0502 for revoking
while a CPU borrow is live and E0382 for consuming a completion twice.
A device can outlive the CPU borrow, so a trusted completion handler and
runtime count must authorize reuse. A lost completion leaves the region busy.
This single-region, single-owner model assumes correct delivery to that region.
It models neither concurrent interrupts nor proof that hardware stopped after
reset. There is no unsafe Rust. Authoring and verification times were untracked.
