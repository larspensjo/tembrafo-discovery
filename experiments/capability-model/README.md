# Capability-layer model (R06, I06, I15)

The [capability-layer step](../../handoff.md#next-step) asks whether
seL4-style integrity and authority confinement hold in a small Rust model of
capability derivation, revocation, untyped memory and device mappings, and
whether the driver containment rules hold under random operation sequences.
Its first work item closes the six gaps the owner's review of 2026-12-04
found in the [containment runtime](../revocation/README.md#containment-extension-i15-r08),
before anything is built on it. Its second work item models capabilities
on their own, and its third folds the runtime into that model. Items 1 to 3
have run so far.

## Item 1: closing the containment gaps

Can each of the six gaps be closed in safe Rust, with a test that fails on the
unfixed runtime and passes on the fixed one?

The revocation experiment's `containment.rs` stays as recorded. Two copies
live here:

- `unfixed.rs` is that file with one change made before any fix: the buffer
  type is a parameter, so that a test can see when the runtime drops a
  buffer. Its ordinary run printed the original's five `ok` lines. It ends
  with the six tests, written against the unfixed API.
- `containment.rs` is the fixed runtime, its ordinary run and the same six
  tests ported to the fixed API. It was revised after the
  [review of 2026-12-05](#review-of-2026-12-05). Neither file uses `unsafe`.

Run from this directory in PowerShell on the [workstation](../../environment.md)
(Ryzen 7 5800X3D, Windows 11 Home build 26300) with rustc 1.99.1
(58cf8f9c3 2026-10-13), default edition, no crates. The session ran the same
rustc and executable commands from Git Bash.

```powershell
New-Item -ItemType Directory -Force build | Out-Null
# Unfixed copy: every gap test fails.
rustc --test unfixed.rs -o build\unfixed_test.exe
if ($LASTEXITCODE -eq 0) { .\build\unfixed_test.exe --test-threads=1 }
rustc --test --cfg gap6 unfixed.rs -o build\unfixed_gap6.exe
# Fixed copy: every gap test passes.
rustc --test containment.rs -o build\containment_test.exe
if ($LASTEXITCODE -eq 0) { .\build\containment_test.exe --test-threads=1 }
rustc containment.rs -o build\containment.exe
if ($LASTEXITCODE -eq 0) { .\build\containment.exe }
rustc --cfg client_frees containment.rs -o build\client_frees.exe
rustc --cfg forge_handle containment.rs -o build\forge_handle.exe
rustc --cfg borrowed_buffer containment.rs -o build\borrowed_buffer.exe
rustc --cfg forged_completion containment.rs -o build\forged_completion.exe
if ($LASTEXITCODE -eq 0) { .\build\forged_completion.exe }
```

The `gap6`, `client_frees`, `forge_handle` and `borrowed_buffer` builds are
expected to fail.

### Results on 2026-12-04

These results are for the version before the review of 2026-12-05. The
[next section](#review-of-2026-12-05) records what the review changed.

On the unfixed copy, all five runnable tests failed, each for the reason its
gap names. The sixth failed to compile. On the fixed copy all six passed.

| Gap | Unfixed copy | Fix in `containment.rs` |
| --- | --- | --- |
| 1. Queues | A completion that queue 1 left in its shared ring retired the command that reused its key after the queue was deleted and re-created. | Submission queues and completion rings are separate, and several queues may share a ring. The runtime reads the ring itself, so no caller supplies an epoch. A ring's epoch advances only when the runtime drains it or a controller reset replaces it. A deleted queue cannot be re-created until its ring's epoch has advanced, and entries it left there retire nothing. A controller reset retires every queue and replaces every ring. |
| 2. Unknown queues | Queue 1 of 1 panicked with an out-of-bounds index in all four entry points: `submit`, `complete`, `queue_reset` and `epoch`. | Every entry point that takes a queue or ring number returns `UnknownQueue` or `UnknownRing`. A ring entry naming a queue that does not complete on that ring retires nothing. |
| 3. Handles | Runtime two read runtime one's handle and discarded through it, which freed runtime two's own region. | A handle carries the issuing runtime's identifier from a process-wide 64-bit counter. Any other runtime refuses it with `ForeignHandle`. |
| 4. Teardown | Ending the run dropped a buffer that was still mapped, with a command outstanding. | `teardown` removes every mapping first, then frees the buffers. It returns the I/O addresses that outstanding commands still name. A runtime dropped without teardown leaks its mapped buffers instead of freeing them. The ordinary run ends with teardown. |
| 5. Address ranges | A two-frame buffer at 0x1000..0x3000 overlapped the next region at 0x2000. | One frame per region: `map` refuses a buffer longer than 4 KiB with `TooLarge`. A larger DMA buffer needs several regions. |
| 6. Payloads | The test did not compile: the reset returns only a count (E0608, cannot index into `usize`). | A write copies its bytes at submission. `delete_queue` and `controller_reset` return each retired command with its region, its direction and, for a write, those bytes, so a retry-safe write can be replayed from a new buffer. |

Each failing test was written before its fix. Porting changed the calls, not
the property the test had failed on. Some assertions exercise operations that
the unfixed copy lacks, so they could not fail there first: the drain,
re-creation and controller-reset checks of gap 1, the `teardown` call of
gap 4, and the replay of gap 6.

The fixed builds:

- **Gap tests.** 6 passed, 0 failed.
- **Ordinary build.** It ran the original scenarios through the new API and
  printed seven `ok` lines, ending with "teardown unmapped 2 regions, then
  freed 2 buffers, 0x3000 quarantined". It exited 0. The only warning is
  the original's, that `mem::forget` of a `Copy` handle does nothing. Two
  scenarios changed with the queue fix. The completion left by deleted
  queue 1 is refused while its ring drains, and the key is reused only
  afterwards. A controller reset discards an unread entry with its ring.
  The original fifth scenario, in which the caller supplied the old epoch,
  has no counterpart, because callers no longer supply one.
- **`client_frees`.** It failed with E0616, as before.
- **`forge_handle`.** It failed with E0451, now on three private fields.
- **`forged_completion`.** It compiled and printed "forged completion
  accepted: address reused". The fixes do not close this open risk. `post`
  stands for anything that can write the completion ring. A failed driver
  with that power can still retire an unfinished command and release its
  I/O address.

`unfixed.rs` has 442 lines and `containment.rs` 650, of which 156 are tests.
Each file needed one build attempt, with no compiler errors in authoring. The
unfixed tests were rebuilt once to remove two warnings from the test code,
and the ordinary run was extended once to remove a warning that
`controller_reset` and `epoch` were used only by tests. One authoring
defect, a call to a method that did not exist, was found by reading before
the first build. Authoring and verification times were untracked. The
author session ran every build.

### Review of 2026-12-05

A review of the item 1 version raised seven findings: four in the runtime,
two in its tests and one missing link from the topic note. Each held when
checked against the code. Before any fix, five new tests ran against a
scratch copy of the 2026-12-04 `containment.rs`, and the old tests ran
against a mutant of that copy. The mutant changed two lines: teardown frees
the buffers before it unmaps them, and `retire` ignores the ring.

| Finding | Version of 2026-12-04 | Fix |
| --- | --- | --- |
| P1. Buffer ownership | The runtime accepted any `B: AsRef<[u8]>`, including a reference to a caller's buffer. After a runtime was dropped without teardown, the caller freed that buffer while its mapping was live: the drop counter read 1, not 0. A buffer stored inline, such as an array, would also move whenever the slot table grew. | `create` takes a `Vec<u8>` and moves its bytes into a heap frame that the runtime owns, so the runtime is no longer generic. The frame's own drop records `Freed` in a per-thread trace, which the tests read. Passing a borrowed buffer fails to compile (`borrowed_buffer`). |
| P2. Request identity | Two writes of the same bytes went to one region. One completed and a reset retired the other. Each result matched both pending requests. | `reap` returns `Done`, and the resets return `Lost`. Each names the queue and the command identifier that `submit` returned. |
| P2. Teardown order | The gap 4 test passed on the mutant whose teardown frees before it unmaps. | Gap 4 maps two regions and checks the trace: both unmaps, then both frees. The ordinary run checks the same order. |
| P2. Ring topology | Ring numbers indexed a table sized by the largest number plus one. Rings 0 and 2 also allocated ring 1. The constructor panicked on the largest `usize` with "attempt to add with overflow". Without overflow checks, the queue would have been left without a ring. | A ring number is a name. The runtime keeps one ring per distinct name, so any number is valid, nothing overflows, and every queue resolves to a ring the runtime holds. |
| P3. Wrong-ring test | The gap 2 test passed on the mutant whose `retire` ignores the ring. Its only wrong-ring entry named a queue that does not exist. | Gap 2 adds two queues on different rings. An entry on the wrong ring retires nothing, and the command then completes on its own ring. |
| P3. Live re-creation | `recreate_queue` on a queue that was never deleted returned success. | It returns `QueueLive`, and the queue's commands stay outstanding. |
| P3. Topic-note link | The [isolation topic note](../../research/isolation/application.md#what-the-model-settles) still listed the six gaps as open. | It links these results and names what is still unverified. |

Results on 2026-12-05, on the same workstation and compiler:

- **Red phase.** On the copy, the six old gap tests passed and the five new
  tests failed, each as the table shows. On its mutant, the six old gap
  tests still passed.
- **Gap tests.** 6 passed, 0 failed. With the same two lines mutated in the
  fixed file, gap 2 failed at its wrong-ring assertion and gap 4 at its
  order assertion. The other four passed.
- **Ordinary build.** It printed the same seven `ok` lines and exited 0. The
  only warning is the `mem::forget` one. The trace now confirms the order
  that the last line reports.
- **`borrowed_buffer`.** It failed with E0308: `create` expects a
  `Vec<u8>` and was given a `&Vec<u8>`.
- **`client_frees` and `forge_handle`.** They failed with E0616 and E0451,
  as before.
- **`forged_completion`.** It still compiles and prints "forged completion
  accepted: address reused".

`containment.rs` now has 790 lines, of which 192 are tests. The review
changes compiled at the first attempt, in nine builds in all. The scratch
copy, its mutant and the five red tests are not kept. The 2026-12-04
version is the one staged in git on 2026-12-05.

### Limits

- The model is still single-threaded, with no interrupts. IOMMU
  invalidation, Delete I/O Submission Queue and controller reset are
  trusted method calls, as before.
- A drain means that the runtime read the ring until it was empty. It
  assumes the NVMe rule that a deleted queue posts nothing once its delete
  has finished (NVMe 2.3, §5.3.4). Deleting and re-creating a single ring
  is not modelled. Only a controller reset replaces rings, and it re-creates
  every queue at once.
- The 4-bit CID generation still wraps after 16 completions on one tag.
  Item 4 of the step is to test that wrap.
- The runtime identifier is checked at run time. A branded-lifetime design
  could make a foreign handle a compile error. It was not tried.
- Leaked buffers stay allocated for the rest of the process. In a kernel
  they would pass to the owner of the device's IOMMU domain. That owner
  must also honour the addresses that teardown leaves quarantined. Neither
  is modelled. Teardown returns no payloads, because it has no reset
  evidence that the commands stopped.
- The copied payloads cost kernel memory per outstanding write, bounded by
  queue depth. The runtime does not decide whether a command is retry-safe.
  The [device evidence](../../research/isolation/device-recovery.md)
  supports replay only for retry-safe NVMe commands.
- The 32-bit epoch and slot-generation counters would panic on overflow in
  a debug build after about 2^32 drains or discards, as the original's
  could.
- A queue and command identifier name a request only until its result
  arrives. The key can then be reused, so a caller must drop its pending
  entry when it reads the result.
- The trace exists only to observe the model. It is kept per thread and
  grows until a test or the ordinary run reads it.
- `forged_completion` stays open, as the
  [containment verdict](../../research/isolation/application.md#driver-containment-and-recovery-i15-r08)
  records.

## Item 2: the capability model

Can a small safe-Rust model of capability derivation, revocation and retype
from untyped memory follow seL4 17.0.0's rules, telling allocation past the
watermark apart from whole-region reset, with each rule's test shown failing
on a version that breaks that rule?

`capabilities.rs` stands alone and does not use `containment.rs`. Item 3
folds the runtime into a copy of it,
[`devices.rs`](#item-3-devices-in-the-capability-model), and leaves this
file unchanged. The file uses no `unsafe`. It was revised after the
[review of item 2](#review-of-item-2-2026-12-05).

### What the model contains

- **Memory.** One 64 KiB root region at 0x10_0000, which boots filled with
  0xa5 to stand for bytes left before boot. Objects are untyped regions,
  4 KiB frames and 16-byte endpoints.
- **Subjects.** Each subject has a fixed array of numbered slots. At boot,
  subject 0 holds the root untyped capability in slot 0 and, in slot k, a
  capability with all rights to subject k's inbox endpoint. Subject k holds
  a read-only copy of that capability. The inboxes live in kernel memory
  outside the root region.
- **Acting subject.** Every operation takes the acting subject's number from
  its caller and works only on that subject's slots. The model trusts the
  number. Private fields stop a caller from building or altering a
  capability, but not from acting as another subject. The harness chooses
  the actor, as seL4 knows which thread made a system call. A result about
  authority confinement therefore assumes an honest harness. If simulated
  clients are ever to call the model directly, each needs an interface
  bound to its own subject.
- **Operations.** `retype` makes one object from an untyped capability.
  `derive` copies a capability or, with a badge, mints one. `transfer` sends
  a capability to another subject over an endpoint, with its rights
  unchanged. `delete`, `revoke`, `read`, `write` and `inspect` complete the
  set. Every new capability records its source as its parent in the
  derivation tree.

### Rules

The model's rules come from the seL4 17.0.0 source ([`untyped.c`][untyped],
[`cnode.c`][cnode], [`objecttype.c`][objecttype], [`boot.c`][boot],
[`thread.c`][thread] and the x86 [`vspace.c`][vspace]), read on
2026-12-05, and from the [seL4 notes](../../research/isolation/sel4.md#capabilities-delegation-revocation-and-reuse).
Two parts are the model's own, as the Source column says: rule 9's
receiver check and rule 11. Line numbers refer to that tag. Each mutant
undoes one rule, or one part of a rule, when the file is built with
`--cfg <mutant>`.

| Rule | Source | Mutant | Tests failed on the mutant |
| --- | --- | --- | --- |
| 1. Derived rights never grow: requested rights above the source's are dropped without an error. A frame capability without Read can neither read nor write, as an x86 frame has no write-only form. Untyped capabilities carry no rights to mask. | `maskCapRights`, objecttype.c 441–506; `maskVMRights`, x86 vspace.c 673–691 | `break_rights`: keep the requested rights | 1, 9 |
| | | `break_write_only`: a frame keeps Write without Read | 1 |
| 2. A badge is set once: only an unbadged endpoint capability can be minted with a badge, and copies keep it. | `updateCapData`, objecttype.c 395–439; Mint, cnode.c 136–155 and 181–185 | `break_badge`: replace the badge | 2 |
| 3. Revoke deletes every descendant, at any depth and in any subject's slots, and nothing else. In the model, the copies made from a plain copy are its descendants; in seL4 they are not. | `cteRevoke`, cnode.c 528–550; the model's own copy tree | `break_revoke`: delete only direct children | 3 |
| | | `break_copy_child`: a copy made from a plain copy goes beside it, as in seL4 | 3 |
| 4. Delete keeps a capability's children in the tree, under its parent. | `emptySlot`, cnode.c 567–592 | `break_reparent`: the children leave the tree | 4 |
| 5. While an untyped capability has children, retype allocates only past the watermark. Freed bytes are not reused, even when the region past the watermark is full. | untyped.c 182–211 | `break_watermark`: reuse the lowest free space, unzeroed | 5, 8, 10 |
| 6. Without children, retype resets first: the watermark returns to the start and every byte below it is zeroed. The root capability boots full, so the first retype zeroes the stale bytes. | untyped.c 182–190, 234–271; boot.c 716 | `break_reset_zero`: reset without zeroing | 5, 6, 8 |
| | | `break_reset_children`: reset even with children | 4, 5, 6, 8, 10 |
| 7. An untyped capability with children cannot be copied (`seL4_RevokeFirst`). | `deriveCap`, objecttype.c 62–102; `ensureNoChildren`, cnode.c 821–834 | `break_revoke_first`: copy it anyway | 7 |
| 8. Copying an untyped capability marks the source full, so the source cannot allocate where its copy does. The copy keeps the source's watermark, so its first reset clears the bytes the source used. | `setUntypedCapAsFull`, cnode.c 396–408, called at 433; `deriveCap` returns the untyped capability unchanged, objecttype.c 81–88; `resetUntypedCap`, untyped.c 234–271 | `break_untyped_full`: leave the source's watermark | 8 |
| | | `break_copy_watermark`: the copy starts at zero | 8 |
| 9. A capability crosses to another subject only over an endpoint capability with Write and Grant, and only to a subject holding a Read capability to the same endpoint. It arrives with the rights it has in the sender's slot. To pass fewer, the sender derives a restricted copy first. | Write: `decodeInvocation`, objecttype.c 654–661. Grant: seL4 manual 17.0.0, §4.2.2; `doNormalTransfer`, thread.c 212–219. Rights kept: `transferCaps`, thread.c 245–298. The receiver check is the model's own. | `break_grant`: Write suffices | 9 |
| | | `break_send_write`: Grant suffices | 9 |
| | | `break_receiver`: deliver to anyone | 9 |
| | | `break_receiver_read`: any capability to the endpoint makes a receiver | 9 |
| | | `break_transfer_rights`: delivery hands over all rights | 9 |
| 10. An object is aligned to its own size, so retype rounds the watermark up first. | `alignUp`, untyped.c 225 | `break_align`: allocate unaligned | 10 |
| 11. Reads and writes need a frame capability with the right, and stay inside the frame. | The model's own; seL4 enforces this with page tables. | `break_bounds`: skip the frame's bounds | 11 |

Four mutants also fail tests of other rules, each through a consequence of
the broken rule. With `break_rights`, a transfer derives through the same
masking, so a sent capability arrives with all rights. With
`break_watermark`, the alignment test's second endpoint fills the gap below
the frame, and a source marked full still allocates. With
`break_reset_zero`, a reset leaves a deleted frame's bytes for the next
object. With `break_reset_children`, every retype that should go past the
watermark lands at the start of the region, over live objects.

### Where the model departs from seL4

- **Derivation tree.** The model makes every copy, mint, transfer and
  retype a child of its source. seL4 places an entry under its source only
  when the source is revocable (`isMDBParentOf`, cnode.c 775–819). Retyped
  capabilities, untyped copies and badge-changing mints are revocable
  (`isCapRevocable`, objecttype.c 1000–1024). An ordinary copy of a copy
  is not. In seL4, revoking such a copy therefore deletes nothing, while the
  model deletes its copies. Both delete everything derived from a retyped
  capability or an untyped capability. Rule 3's test fixes the model's
  choice: it revokes a plain copy and expects the copies made from it to
  go, and `break_copy_child`, which places them as seL4 does, fails it.
  Work built on the model, such as item 3's device mappings, inherits the
  model's guarantee. In seL4 the same guarantee comes only from revoking a
  retyped or untyped capability or a badge-setting mint.
- **Frame rights.** They follow seL4's x86 code: read and write, read
  only, or kernel-only. Other architectures were not checked.
- **Badges.** The model refuses a badge on a frame. seL4's x86
  `Arch_updateCapData` returns the frame capability unchanged.
- **Transfer.** The caller names the receiver, and the model checks that
  the receiver could be waiting on the endpoint. seL4 delivers to the
  thread that is waiting. seL4 also unwraps a sent endpoint capability that
  names the endpoint the message travels on: the receiver gets only its
  badge, even when the badge is zero (thread.c 264–274). The model delivers
  such a capability whole, so there it hands over more authority than seL4
  would. A restricted copy that a sender derives before sending stays in
  the sender's slots, as in seL4, and counts when whole capability spaces
  are compared.
- **Scope.** One object per retype; seL4 retypes up to its fan-out limit at
  once. Slots are fixed arrays, not CNode objects, and there are no
  threads, page tables, notifications or device untyped regions. Revoke and
  reset run to completion; seL4 preempts both.

### Command

Run from this directory in PowerShell on the same workstation and compiler
as item 1. Each build in the session was preceded by a check that refused
to run with less than 5,000 MB of free memory, as the shared host
requires. Since the review of item 2, warnings are errors (`-D warnings`).

```powershell
New-Item -ItemType Directory -Force build | Out-Null
rustc --test -D warnings capabilities.rs -o build\capabilities_test.exe
if ($LASTEXITCODE -eq 0) { .\build\capabilities_test.exe --test-threads=1 }
rustc -D warnings capabilities.rs -o build\capabilities.exe
if ($LASTEXITCODE -eq 0) { .\build\capabilities.exe }
# Each mutant must fail the tests the table names.
$mutants = 'break_rights', 'break_write_only', 'break_badge', 'break_revoke',
    'break_copy_child', 'break_reparent', 'break_watermark',
    'break_reset_zero', 'break_reset_children', 'break_revoke_first',
    'break_untyped_full', 'break_copy_watermark', 'break_grant',
    'break_send_write', 'break_receiver', 'break_receiver_read',
    'break_transfer_rights', 'break_align', 'break_bounds'
foreach ($m in $mutants) {
    rustc --test -D warnings --cfg $m capabilities.rs -o "build\$m.exe"
    if ($LASTEXITCODE -eq 0) { & ".\build\$m.exe" --test-threads=1 }
}
```

### Results on 2026-12-05

These results are for the version before the review of item 2. The
[next section](#review-of-item-2-2026-12-05) records what the review
changed.

- **Red phase.** The eleven tests were written first, against a base
  version that had the operations but none of the rules. It allocated at an
  unaligned watermark that never reset, copied requested rights and badges
  unchecked, transferred without checks, orphaned the children of a deleted
  capability, revoked only direct children, and read and wrote without
  checks. All eleven tests failed. Ten failed at the assertion that names
  their rule. Rule 5's test failed on stale bytes (0xa5) in a new frame,
  because the base version also lacked rule 6's zeroing. The base version is
  not kept; the mutants reproduce each rule's failure.
- **Tests.** 11 passed, 0 failed, with no warnings.
- **Ordinary build.** It printed five `ok` lines and exited 0, with no
  warnings: the first retype resets the root region, a read-only copy
  reaches subject 1, a badge cannot change, the region is full while its
  children live, and revoke reaches subject 1 before the region resets to
  zero.
- **Mutants.** All thirteen compiled without warnings, and each failed the
  tests the table lists. No rule here is enforced by the compiler. The type
  system keeps capabilities inside the model, since a caller names only slot
  numbers and cannot build or alter a capability, but each of the eleven
  rules is a run-time check that only its test guards.

`capabilities.rs` has 712 lines, of which 239 are tests and 44 the
ordinary run. All 16 builds compiled at the first attempt: the red build,
the tests, the ordinary build and the thirteen mutants. The red build
warned that two helpers were not yet used. Free memory before the builds
was between 6,999 and 7,426 MB. Authoring and verification times were
untracked.

### Review of item 2, 2026-12-05

A review of the item 2 version raised seven findings: a frame-rights rule,
the transfer protocol, an unstated trust assumption, three gaps in the
tests and a missing link from the topic note. Each held when checked
against the code and the seL4 17.0.0 source. Before any fix, four new
mutants for the test gaps were added to the old code and run against the
old tests. Two new assertions for the first two findings then ran against
the old code.

| Finding | Version before the review | Fix |
| --- | --- | --- |
| 1. x86 frame rights | Rights were masked bit by bit, so a Write-only copy of a read/write frame could write. Rule 1's test checked only that it could not read. seL4 on x86 makes that copy kernel-only (`maskVMRights`). The handoff said all eleven rules come from the seL4 source, but rule 11 and rule 9's receiver check are the model's own. | A frame capability without Read loses Write too. Rule 1 asserts that its write is refused (`break_write_only`). The handoff, the file's header and the rules table say which parts are the model's own. |
| 2. Rights during transfer | `transfer` took a rights mask from the sender and applied it on delivery. Rule 9's successful transfer relied on it to turn a full frame capability into a read-only one. seL4 derives the sent capability without a mask (`transferCaps`). | `transfer` takes no mask, and a capability arrives with its rights (`break_transfer_rights`). To pass fewer, the sender derives a restricted copy first. Rule 9 and the ordinary run now do so. The departures record seL4's unwrapping of any capability to the sending endpoint, badge zero included. |
| 3. Acting subject | The README said subjects name only their own slots. Every operation takes the acting subject's number from its caller, and the model trusts it. | The README and the comment on `Space` state the assumption: the harness chooses the actor. The code is unchanged, because item 4's tests will choose actors in the harness. |
| 4. Inherited watermark | Rule 8 copied a fresh untyped capability, whose watermark is zero. A copy that always started at zero passed all eleven tests (`break_copy_watermark`). | Rule 8 deletes a written frame's only capability, copies the now childless untyped capability, retypes through the copy and reads zero at the reused address. |
| 5. Revoking a copy | Rule 3 revoked only the retyped frame capability, which cannot tell the model's copy tree from seL4's. A version that places copies as seL4 does passed all eleven tests (`break_copy_child`). | Rule 3 first revokes a plain copy. The copies made from it go, in both subjects. The copy, its source and its sibling stay. The test and the table mark this as the model's own guarantee. |
| 6. Endpoint rights | Rule 9 never sent with Grant alone, nor to a subject holding the endpoint without Read. Dropping either check passed all eleven tests (`break_send_write`, `break_receiver_read`). | Rule 9 adds both refusals and checks after each that the destination slot stays empty. |
| 7. Topic-note link | The [isolation topic note](../../research/isolation/application.md#open-questions-for-the-next-steps) linked item 1 but not item 2. | Its capability-layer question links these results and leaves the property-test verdict open. |

Results on 2026-12-05, on the same workstation and compiler, every build
with `-D warnings`:

- **Gap check.** With the four new mutants added to the old code, the old
  tests passed 11 of 11 on the unmutated build and on each mutant.
- **Red phase.** On the old code, the two new assertions failed and the
  other nine tests passed. The Write-only frame capability wrote: `Ok(())`
  where `NoRight` was expected. A full frame capability sent with a Read
  mask arrived with Read alone: `Rights(1)` where `Rights(7)` was expected.
  That assertion used the old signature and was replaced by rule 9's new
  checks.
- **Tests.** 11 passed, 0 failed.
- **Ordinary build.** It printed the same five `ok` lines and exited 0.
- **Mutants.** All nineteen compiled and each failed the tests the table
  lists, at an assertion about its own rule. `break_rights` now also fails
  rule 9, as the table explains. `break_revoke` now fails first at the
  revoked plain copy, where subject 1's copy survives.

`capabilities.rs` now has 822 lines, of which 291 are tests and 44 the
ordinary run. The review took 29 builds: five for the gap check, one red,
the tests, the ordinary build, the nineteen mutants, and the tests and
ordinary build again after a comment changed. Each compiled at the first
attempt. One scripted run passed its arguments to `rustc` in the
wrong order and built nothing. One build was refused at 4,975 MB free while
another worktree compiled, and ran once memory recovered. Free memory
before the builds was between 5,026 and 6,683 MB. The red assertions and
the gap-check build are not kept; the mutants reproduce every failure
except the old signature's.

### Limits

- The tests are eleven chosen scenarios. Random operation sequences and
  checks of integrity and authority confinement as properties are items 4
  and 5 of the step.
- The model trusts the acting subject's number that its caller gives.
  Authority confinement shown with the model holds only for a harness that
  names the real actor.
- The rules were taken from the seL4 C source at one tag, not from its
  proofs. The model reproduces the behaviour it tests, not seL4's
  invariants.
- Each mutant is one plausible way to break its rule, not every way.
- The model is single-threaded and has 64 KiB of memory, so it cannot show
  the cost of revoking or resetting large regions.
- Rule 9's receiver check stands in for an IPC rendezvous. Who may send to
  whom is fixed only by which endpoint capabilities subject 0 hands out.

## Item 3: devices in the capability model

Can the fixed device runtime be folded into the capability model? Device
mappings must become children of frame capabilities, a frame must be
reclaimed only after its mappings are removed, and the runtime's rules on
keys, I/O addresses and ring epochs must still hold. Each new rule's test
must fail on a version without the rule, and each rule's mutant must fail
that test and no other.

`devices.rs` is a copy of `capabilities.rs` with the runtime of
`containment.rs` folded in. Both sources stay as recorded, so that items 1
and 2 remain reproducible. The copy keeps rules 1 to 11 and their eleven
tests unchanged, but not their mutants. The files use no `unsafe`.

### What the fold changes

- **Devices.** `boot_with_devices` gives subject 0 a capability to device n
  in slot `subjects + n`. A device has its own IOMMU domain and the queues
  and completion rings of `containment.rs`. Retype cannot make one.
- **Mappings.** `map` takes a device capability and a frame capability. It
  makes a mapping capability: a child of the frame capability, with that
  capability's rights, at an I/O address that the kernel allocates in the
  device's domain. Two operations remove the mapping: deleting the mapping
  capability, or revoking a capability above it, such as the frame
  capability given to `map`. Revoking the mapping capability itself
  removes only its descendants, and the mapping stays. A copy of a mapping
  capability is an unmapped frame capability.
- **Frames.** The runtime no longer owns buffers. A frame is an object in
  untyped memory, reclaimed when its region resets. A region resets only
  when it has no descendants left, and a live mapping is one.
- **Commands.** `submit` takes a device capability and a mapping
  capability. The command records its queue, its command identifier, its
  I/O address and, for a write, a copy of the whole frame as it is at
  submission. It is not a capability
  and does not hold the frame. Once its mapping is gone, it holds only its
  key and its I/O address, as the
  [containment verdict](../../research/isolation/application.md#driver-containment-and-recovery-i15-r08)
  refined the children rule.
- **Device and kernel side.** `post`, `dma_read` and `dma_write` stand for
  the device, and `reap` for the kernel reading a ring. They take a device
  number. `delete_queue`, `recreate_queue` and `controller_reset` need the
  device capability and stand for reset evidence, as before.
- **Trace.** A per-thread trace records each removed translation
  (`Unmapped`) and each region reset (`Reset`), in order.

The six gaps of item 1 map onto the new rules:

- Shared rings and epochs (gap 1) are rules 18 and 19.
- Unknown numbers (gap 2) are refused in rule 15's test, and entries on
  the wrong ring in rule 17's.
- A handle from another runtime (gap 3) becomes a mapping in another
  device's domain, refused by rule 15.
- Teardown (gap 4) splits in two. Reusing a frame during a run becomes
  revoke: rules 12 and 13 make a frame wait for the removal of its
  mappings. The ordinary run ends by revoking its untyped region, which
  removes the last mapping before the region resets. Shutdown is not
  covered. Dropping `Space` discards the memory and the simulated device
  together without recording an unmap, so item 1's guarantee for a runtime
  dropped while a device outlives it has no counterpart here.
- One frame per region (gap 5) is now structural: a frame object is one
  4 KiB page, and a mapping maps one frame.
- Payloads (gap 6) are rule 19.

### Device rules

Rules 12 to 14 follow the seL4 17.0.0 x86 source ([`iospace.c`][iospace]
and the x86-64 [`objecttype.c`][objecttype64]), read on 2026-12-05. Rules
15 to 19 carry over the runtime's rules from item 1. Each mutant undoes
one rule, or one part of a rule, when the file is built with
`--cfg <mutant>`.

| Rule | Source | Mutant | Tests failed on the mutant |
| --- | --- | --- | --- |
| 12. A mapping is a capability, the child of the frame capability it maps. It holds the frame like any descendant: the region does not reset under it, and revoking an ancestor, including that frame capability, removes it. A copy of a mapping capability is an unmapped frame capability. | Child: the model's own, as seL4 maps the frame capability itself. Copy: `Mode_deriveCap`, x86-64 objecttype.c 66–68 | `break_map_child`: the mapping has no parent | 12 |
| | | `break_map_parent`: the mapping goes beside the frame capability, under its parent | 12 |
| | | `break_copy_mapping`: a copy claims the mapping too | 12 |
| 13. Removing a mapping, by delete or revoke, removes and invalidates the device's translation. | `Mode_finaliseCap`, x86-64 objecttype.c 102–117, calls `unmapIOPage`, iospace.c 464–499; AMD IOMMU rev. 3.05, §2.4.1 | `break_invalidate`: leave the translation | 13 |
| 14. The device may read a mapped frame only if the mapping has Read, and write it only with Write too. A kernel-only frame capability cannot be mapped. | `decodeX86IOMapInvocation`, iospace.c 382–391, without its rights mask: write-only DMA is outside this experiment (see below) | `break_map_rights`: the device may always write | 14 |
| 15. A command goes to a device only through a mapping into that device's own domain. | The model's own (item 1, gap 3) | `break_wrong_device`: accept another device's mapping | 15 |
| 16. An outstanding command holds its I/O address after its mapping is removed, until the command retires. Its frame is released anyway. | Item 1's refinement of the children rule; AMD §2.4.1 | `break_quarantine`: only mappings hold an address | 16 |
| | | `break_quarantine_last`: a retiring command releases the address while another still names it | 16 |
| 17. A completion retires at most one command: the one its key names, if that queue completes on the ring the entry came from and the CID's generation bits match. | NVMe 2.3, §4.2, and Linux's NVMe generation counter (item 1) | `break_wrong_ring`: accept an entry from another ring | 17 |
| | | `break_generation`: ignore the generation bits | 17 |
| 18. A deleted queue returns, and reuses its keys, only after its own ring has been drained or replaced. | NVMe 2.3, §5.3.4 (item 1) | `break_epoch`: skip the epoch check | 18 |
| | | `break_epoch_any`: draining any of the device's rings counts | 18 |
| 19. A controller reset retires every queue's commands and replaces every ring, discarding unread entries. A lost write returns the whole frame as it was at submission. | NVMe 2.3, §3.7.2 (item 1) | `break_payload`: a write keeps no copy | 19 |
| | | `break_payload_prefix`: a write keeps its first 16 bytes | 19 |
| | | `break_reset_rings`: keep the unread entries | 19 |
| | | `break_reset_scope`: reach only the first ring and queue | 19 |

Each test was written so that it exercises only its own rule's failure.
Rule 13's test therefore removes mappings with `delete`. A check of
invalidation through `revoke` would also fail on `break_map_child`,
because revoke would no longer reach the mapping. Rule 12's test checks
that revoke deletes the mapping capability, and the ordinary run checks
that the translation goes with it. Both paths call the same removal code.

The five mutants added after the
[review of item 3](#review-of-item-3-2026-12-06) mark gaps that the first
tests let through.

Some checks have no mutant. They refuse unknown device, queue and ring
numbers, a device as a retype target, and a kernel-only frame capability
in `map`. Without them a call would panic or return another error. Without
the last, the mapping would grant the device nothing.

### Where the fold departs from seL4 and from item 1

- **Mapping as a child.** seL4 maps the frame capability itself, refuses
  one that is already mapped (iospace.c 333–338), and lets the caller choose
  the I/O address. The model makes each mapping a new capability under the
  frame capability and lets the kernel choose the address, as
  `containment.rs` did, so that it can quarantine the address. A seL4 user
  can copy the frame capability and map the copy, but the trees then differ
  in who can remove the mapping by revocation. In seL4 the mapped copy is
  itself the mapping. Revoking it removes nothing, and revoking a plain
  copy above it removes nothing either, because seL4 places an entry under
  its source only when the source is revocable (`isMDBParentOf`, cnode.c
  775–789). Only deleting the mapped copy, or revoking a revocable
  ancestor such as the retyped frame capability or its untyped capability,
  removes the mapping. In the model, revoking any capability above the
  mapping capability removes it, including a plain copy given to `map`, as
  item 2's [copy tree](#where-the-model-departs-from-sel4) implies. Rule
  12's test revokes such a copy and checks that a sibling copy's mapping
  survives.
- **Rights.** seL4's I/O map takes a rights mask. The model takes none: a
  mapping has its frame capability's rights, and a subject that wants
  fewer derives a restricted copy first, as for transfers. That covers
  read-only DMA but not write-only DMA. seL4 can give the device a
  write-only translation of a read/write frame by asking for Write alone
  (iospace.c 385–389). In the model a frame capability without Read is
  kernel-only, as on x86, and `map` refuses it. A device that only fills
  a buffer therefore receives Read too: more authority than seL4 would
  grant. Write-only DMA is outside this experiment.
- **Devices.** seL4 on x86 supports only Intel VT-d and has no device
  queues. The queue, ring and command rules are the runtime's, from NVMe.
- **Revoking a device capability** removes only its copies. Mappings made
  through it stay under their frames, and their commands stay outstanding.
  To cut a device off a frame, a subject revokes the frame. The device
  capability's rights are not checked.
- **Commands and DMA.** In `containment.rs` the runtime owned each buffer
  and `teardown` ended a run. Here the frames belong to the capability
  model, and revoke takes teardown's place within a run, but not at
  shutdown (see the gap 4 entry above). The item 1 builds that had to fail
  to compile (`client_frees`, `forge_handle`, `borrowed_buffer`) have no
  counterpart: capabilities are private, as in item 2. The tests call
  `dma_read` and `dma_write` themselves. A command's operation and I/O
  address are bookkeeping and do not move bytes.
- **Replay.** A write's payload is the frame as it was at submission. A
  holder of a write capability can change the frame afterwards, and a
  device's `dma_read` sees the current bytes. A replay therefore resends
  the bytes the device saw only if the frame stayed unchanged while the
  write was outstanding. The model does not enforce that.

### Command

Run from this directory in PowerShell on the same workstation and compiler
as items 1 and 2. On the shared host every build must refuse to start
with less than 5,000 MB of free memory, so the recipe calls `rustc` only
through `Invoke-GuardedRustc`, which checks just before each build and
stops the recipe when it refuses. The session ran the same `rustc` and
executable commands from Git Bash, behind the same check.

```powershell
function Invoke-GuardedRustc {
    $freeMb = [int]((Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory / 1024)
    if ($freeMb -lt 5000) { throw "Refused: $freeMb MB free, below 5,000 MB" }
    rustc @args
}
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force build | Out-Null
Invoke-GuardedRustc --test -D warnings devices.rs -o build\devices_test.exe
if ($LASTEXITCODE -eq 0) { .\build\devices_test.exe --test-threads=1 }
Invoke-GuardedRustc -D warnings devices.rs -o build\devices.exe
if ($LASTEXITCODE -eq 0) { .\build\devices.exe }
Invoke-GuardedRustc -D warnings --cfg forged_completion devices.rs -o build\dev_forged_completion.exe
if ($LASTEXITCODE -eq 0) { .\build\dev_forged_completion.exe }
# Each mutant must fail its own rule's test and no other.
$mutants = 'break_map_child', 'break_map_parent', 'break_copy_mapping',
    'break_invalidate', 'break_map_rights', 'break_wrong_device',
    'break_quarantine', 'break_quarantine_last', 'break_wrong_ring',
    'break_generation', 'break_epoch', 'break_epoch_any', 'break_payload',
    'break_payload_prefix', 'break_reset_rings', 'break_reset_scope'
foreach ($m in $mutants) {
    Invoke-GuardedRustc --test -D warnings --cfg $m devices.rs -o "build\dev_$m.exe"
    if ($LASTEXITCODE -eq 0) { & ".\build\dev_$m.exe" --test-threads=1 }
}
```

The `throw` ends the recipe at the refused build. Run it again once memory
recovers; builds that already finished can be skipped.

### Results on 2026-12-05

These results are for the version before the review of item 3. The
[next section](#review-of-item-3-2026-12-06) records what the review
changed.

- **Red phase.** The eight device tests were written first, against a base
  version that had the device operations but none of rules 12 to 19. All
  eight failed, each at an assertion about its own rule, and the eleven
  item 2 tests passed. A copy of a mapping capability carried the mapping
  (rule 12). The device wrote through a deleted mapping (13) and through a
  read-only one (14). Device 1 accepted a command through device 0's
  mapping (15). A new mapping took the I/O address an outstanding command
  named (16). A stale completion retired the command that reused its tag
  (17). A deleted queue returned before its ring drained (18). A lost
  write came back without its bytes (19). The base version is not kept;
  the mutants reproduce each failure.
- **Tests.** 19 passed, 0 failed.
- **Ordinary build.** It printed six `ok` lines and exited 0. A driver
  maps its copy of a frame. Revoking the frame removes the mapping, and the
  device faults. The frame is reclaimed and zeroed while its I/O address
  stays held for two outstanding commands. Deleting the queue releases the
  address and returns the write's bytes. The queue returns after its ring
  drains and reuses the key. A controller reset discards an unread
  completion.
- **Mutants.** All eleven compiled without warnings. Each failed its own
  rule's test, at an assertion about that rule, and passed the other 18.
- **`forged_completion`.** It compiled and printed "forged completion
  accepted: address reused" after the six `ok` lines. When the driver can
  write the ring, a completion for an unfinished command releases the
  command's I/O address, which the next mapping takes. The fold does not
  close this open risk.

The compiler enforces none of rules 12 to 19, since every mutant compiled.
The type system still keeps capabilities, mappings and commands inside the
model: a caller names slot, device, queue and ring numbers only.

`devices.rs` has 1,504 lines. The model takes 858, the ordinary run 93,
item 2's tests 291 and the device tests 260. Each of the 15 builds
compiled at the first attempt: the red build, the tests, the ordinary
build, the eleven mutants and `forged_completion`. The red build warned
that `invalidate` was not yet used; every other build ran with
`-D warnings`. One authoring defect was found by reading before the first
build: rule 19's stale entry named the read's key, but the command that
reuses a key after a reset takes tag 0, the write's. The guard refused two
attempts at 4,639 and 4,710 MB free while other worktrees compiled. They
ran once memory recovered. Free memory before the builds was between 5,104
and 8,003 MB. Authoring and verification times were untracked.

### Review of item 3, 2026-12-06

A review of the staged item 3 version raised eight findings: five on what
the README claims and three on gaps in the checks. Each held when checked
against the code and the seL4 17.0.0 source. None found a defect in the
rules themselves, so the model's behaviour is unchanged. Before any test
changed, five new mutants for the coverage gaps were added and run against
the old tests.

| Finding | Version before the review | Fix |
| --- | --- | --- |
| 1. Revoking a mapping | The README said that revoking the mapping capability removes the mapping. `revoke` keeps the named capability and deletes only its descendants, so the mapping stayed. | The README names the two ways to remove a mapping: deleting it, or revoking a capability above it. Rule 12 revokes a mapping capability and checks that it stays mapped. |
| 2. The tree in seL4 | The README said that a seL4 user gets the same tree by copying a frame capability and mapping the copy. In seL4, revoking a plain copy reaches nothing (`isMDBParentOf`). Rule 12 deleted the copies before revoking, so it could not show which capability the mapping hung under (`break_map_parent`). | The README says which ancestors can remove a mapping in each system. Rule 12 maps two plain copies, revokes one, and checks that its mapping goes, that the copy stays and that the sibling's mapping survives. |
| 3. Write-only DMA | Rule 14 was credited to seL4's I/O map, which can give a device a write-only translation of a read/write frame. The model cannot. | The rules table and the departures mark write-only DMA as outside the experiment. A device that only fills a buffer gets Read too. |
| 4. Teardown | The README said that revoke replaces item 1's teardown. The ordinary run ended with a frame still mapped. | The ordinary run ends by revoking its untyped region with a command outstanding. The trace shows the unmap before the reset, and the address stays held. The README marks shutdown with a device that outlives the model as not modelled. |
| 5. Replay | The README promised the bytes a write was submitted with. The device reads the frame's current bytes, so the two differ if the frame changes. Rule 19 compared three of the 4,096 bytes (`break_payload_prefix`). | The README says that a replay matches what the device read only if the frame stayed unchanged. Rule 19 writes distinguishable bytes through the last offset and compares the whole payload. |
| 6. Two retirements | Rule 16 used one command. The ordinary run's two-command check read `quarantined()`, which never consults the allocator (`break_quarantine_last`). | Rule 16 submits two commands, retires one, maps a new frame and checks the address it gets. It checks reuse again after the second retires. |
| 7. Ring scope | Rule 18 had one ring. Rule 19 reset one queue on one ring (`break_epoch_any`, `break_reset_scope`). | Rule 18 adds a second ring and checks that draining it leaves the deleted queue blocked. Rule 19 puts a command and an unread entry on each of two rings and checks both queues' results and both rings after the reset. |
| 8. Recipe | The PowerShell command called `rustc` directly, skipping the host's 5,000 MB check. | Every build goes through `Invoke-GuardedRustc`, which throws and ends the recipe when memory is short. The session checked the function with `rustc --version` and a forced refusal. |

Results on 2026-12-06, on the same workstation and compiler, every build
with `-D warnings`:

- **Gap check.** With the five new mutants added and the tests unchanged,
  the old tests passed 19 of 19 on the unmutated build and on each mutant.
- **Tests.** With the strengthened tests, 19 passed, 0 failed, on the
  unmutated build. The new assertions check behaviour that the version
  before the review already had, so no assertion failed on it; the gap
  mutants are their red phase.
- **Ordinary build.** It printed seven `ok` lines and exited 0. The new
  last line reads "revoking the region removed the last mapping before its
  reset, 0x2000 held".
- **Mutants.** All sixteen compiled. Each failed its own rule's test at an
  assertion about that rule, and passed the other 18. `break_map_child` now
  fails first at the revoked copy whose mapping survives.
- **`forged_completion`.** It still prints "forged completion accepted:
  address reused", then the end-of-run line.

`devices.rs` now has 1,591 lines: the model 892, the ordinary run 109,
item 2's tests 291 and the device tests 297. The review took 25 builds:
six for the gap check, the tests, the ordinary build, the sixteen mutants
and `forged_completion`. Each compiled at the first attempt. Builds waited
for free memory to reach 5,100 MB, and free memory before them was between
5,238 and 5,872 MB. The gap-check copy, with the old tests, is not kept;
the staged version of `devices.rs` has those tests.

### Limits

- The device tests are eight chosen scenarios. Random operation sequences, the
  16-completion generation wrap and checks against an independent record
  of the device's work are items 4 and 5 of the step.
- `forged_completion` stays open, as the
  [containment verdict](../../research/isolation/application.md#driver-containment-and-recovery-i15-r08)
  records.
- Invalidation through revoke is checked by the ordinary run, not by a
  test, for the reason given under the rules table.
- Shutdown with a device that outlives the model is not modelled, so
  item 1's teardown guarantee has no counterpart.
- Write-only DMA is outside the experiment. A device that only fills a
  buffer gets Read as well.
- A replayed write resends the frame as it was at submission, which
  matches what the device read only if the frame stayed unchanged.
- The model is single-threaded, with no interrupts. IOMMU invalidation,
  queue deletion and controller reset are trusted method calls, as in
  item 1. The model also trusts the acting subject, as in item 2.
- A lost write's copy is the whole 4 KiB frame. The model does not decide
  whether a command is retry-safe.
- `delete_queue` and `controller_reset` return lost writes' bytes to
  whichever subject presents the device capability. The model does not
  check that this subject may read the frames the writes came from. An
  authority-confinement check in item 4 should count that path.
- The 32-bit epoch counter would panic on overflow in a debug build after
  about 2^32 drains or resets.
- Every build still compiles `devices.rs` alone with `rustc`. Since
  2026-12-06 it includes the model from `devices_caps.rs` and the tests
  from `devices_rules.rs` and `devices_device_rules.rs`, a move-only
  split that changed no code. On 2026-12-06, on the same workstation and
  compiler, the tests, the ordinary run, `forged_completion` and the
  sixteen mutants gave the same results in 18 builds before the split and
  18 after, with free memory between 6,696 and 7,012 MB.

[untyped]: https://github.com/seL4/seL4/blob/17.0.0/src/object/untyped.c
[cnode]: https://github.com/seL4/seL4/blob/17.0.0/src/object/cnode.c
[objecttype]: https://github.com/seL4/seL4/blob/17.0.0/src/object/objecttype.c
[boot]: https://github.com/seL4/seL4/blob/17.0.0/src/kernel/boot.c
[thread]: https://github.com/seL4/seL4/blob/17.0.0/src/kernel/thread.c
[vspace]: https://github.com/seL4/seL4/blob/17.0.0/src/arch/x86/kernel/vspace.c
[iospace]: https://github.com/seL4/seL4/blob/17.0.0/src/arch/x86/object/iospace.c
[objecttype64]: https://github.com/seL4/seL4/blob/17.0.0/src/arch/x86/64/object/objecttype.c
