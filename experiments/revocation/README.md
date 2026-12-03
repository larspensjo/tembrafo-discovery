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
rustc --cfg drop_in_flight model.rs --out-dir build; .\build\model.exe
rustc --cfg wrong_region model.rs --out-dir build; .\build\model.exe
```

The ordinary run exercises two outstanding requests, independent completions,
discard and rebuild. The two negative builds should report E0502 for revoking
while a CPU borrow is live and E0382 for consuming a completion twice.
A device can outlive the CPU borrow, so a trusted completion handler and
runtime count must authorize reuse. A lost completion leaves the region busy.
This single-region, single-owner model assumes correct delivery to that region.
It models neither concurrent interrupts nor proof that hardware stopped after
reset. There is no unsafe Rust. Authoring and verification times were untracked.

The last two builds show what the model does not catch. On 2026-12-03, with
rustc 1.99.1 on a second Windows 11 machine, both compiled without errors and
exited 0. `drop_in_flight` drops a region with a request outstanding, which
would free a buffer the device can still write. `wrong_region` delivers one
region's completion to another, after which `discard` succeeds while that
region's own request is outstanding. Nothing ties a completion to its region
or keeps the buffer alive until completion. Candidate fixes to compare: the
runtime keeps the buffer until the device completes, completions carry their
region's identity, or separate client and allocator handles share the state.
Safe Rust may skip a destructor with `mem::forget`, so no fix can rely on a
token's `Drop` running.
[Rust standard library](https://doc.rust-lang.org/std/mem/fn.forget.html#safety)
