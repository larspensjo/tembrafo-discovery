# Development workstation

Inventory checked 2026-11-30 using Windows CIM and the [GPU observation](research/gpu/research.md#local-hardware-observation).

| Component | Observation |
| --- | --- |
| OS and virtualization | Windows 11 Home build 26300. CIM reports a hypervisor present. WSL lists no installed distributions. A bootable guest configuration still needs testing. |
| CPU and board | Ryzen 7 5800X3D, ASUS ROG STRIX B550-F GAMING |
| Memory | Two 16 GiB DDR4 modules, configured speed reported as 2666. CIM documents this field in MHz, but on 2026-12-03 a second machine's DDR4-3200 modules reported 3200 in it, so read it as 2666 MT/s. In dual channel the theoretical peak is 2 × 8 B × 2666 MT/s ≈ 42.7 GB/s. The channel assignment and the modules' rated speed were not recorded. [CIM property](https://learn.microsoft.com/en-us/windows/win32/cimwin32prov/win32-physicalmemory) |
| Graphics | GeForce RTX 3070 Ti, 8 GiB, Windows driver 621.24 |
| Storage | One detected disk, WDS100T1X0E-00AFY0 (WD_BLACK SN850), 1,000,202,273,280 bytes. Physical NAND-write counters and FDP/ZNS support are unverified. |
| PCI devices | Intel I225-V Ethernet, AMD USB 3.10 host controllers, two High Definition Audio controllers, AMD SMBus |

```powershell
Get-CimInstance Win32_OperatingSystem | Select-Object Caption,BuildNumber
Get-CimInstance Win32_ComputerSystem | Select-Object HypervisorPresent
Get-CimInstance Win32_BaseBoard | Select-Object Manufacturer,Product
Get-CimInstance Win32_Processor | Select-Object Name
Get-CimInstance Win32_PhysicalMemory | Select-Object Capacity,ConfiguredClockSpeed
Get-CimInstance Win32_DiskDrive | Select-Object Model,Size
Get-CimInstance Win32_PnPEntity | Where-Object DeviceID -like 'PCI*' | Select-Object Name
```

Use Windows for replay and Vulkan. Use a VM for guest interfaces and boot
experiments. Physical NVK, Linux scheduling and ext4/F2FS tests await a
dedicated setup. The system SSD is outside the destructive-test plan.

A GPU-accelerated guest also awaits the Linux setup. The Venus renderer
requires a Linux or Android host, and Hyper-V Discrete Device Assignment
requires a Windows Server host.
[Venus requirements](https://docs.mesa3d.org/drivers/venus.html#requirements) ·
[DDA prerequisites](https://learn.microsoft.com/en-us/windows-server/virtualization/hyper-v/deploy/deploying-graphics-devices-using-dda)

Record the machine in each experiment README when a run uses a different
computer from this inventory.

**Boot stick (2026-12-07).** A Verbatim Store 'n' Go 64 GB USB stick
(62,026,416,128 bytes, disk 1 under Windows) with an MBR layout: `PROBE`
1 GB FAT32, `LINUXLIVE` 8 GB FAT32 (Ubuntu 26.04.1 live files),
`BACKUP` 32 GB NTFS and about 20 GB unallocated, kept for a later OS's
data partition. It is for bare-metal boots of experiments; its backups
are second copies, because an experimental OS's own USB driver could
damage the whole stick.
It booted the boundary probe and Ubuntu on 2026-12-07. Ubuntu's first
boot made an 18 GB ext4 fourth partition in the unallocated space, so
that space is no longer free. The ASUS
firmware lists one entry per partition under F8 and opens Setup when an
EFI program returns.
[Layout, checklist and results](experiments/boundary-probe/README.md#bare-metal-run-on-2026-12-07)

For a custom x86 guest, QEMU on Windows can use WHPX if the Windows
Hypervisor Platform feature is enabled. QEMU was absent from PATH during the
inventory. Verify the installed features and boot a guest before relying on
accelerated timings. [QEMU Windows host requirements](https://www.qemu.org/docs/master/system/whpx.html)

Observed 2026-12-06 for the [boundary probe](experiments/boundary-probe/README.md):

- The Windows Hypervisor Platform and Virtual Machine Platform features are
  enabled. Virtualization-based security runs with memory integrity (HVCI)
  and kernel-mode hardware-enforced stack protection, so Windows itself
  runs as the root partition of Hyper-V, and its TLB misses also walk
  nested page tables.
- The owner installed QEMU 11.1.0 (v11.1.0-12130-ge470268ff4) in
  `C:\Program Files\qemu`, not on PATH, with the `tcg` and `whpx`
  accelerators and UEFI firmware `share\edk2-x86_64-code.fd`. A UEFI guest
  boots with `-accel whpx -machine q35 -cpu host`. Its CPUID reports the
  hypervisor vendor `Microsoft Hv`, no PCID and no invariant-TSC bit;
  `-cpu host,+pcid` is refused because WHPX does not offer PCID. The
  AHCI disk refuses a read-only FAT drive; `virtio-blk-pci` accepts it.
- The TSC runs at 3.3937 GHz against `QueryPerformanceCounter`. Successive
  TSC reads differ in steps of 34 ticks (10 ns), in a guest and in Windows
  alike.
- CPUID Fn8000_0021 EAX bit 2, "LFENCE always dispatch serializing", is
  clear in a guest and in Windows alike. Whether the hypervisor or Windows
  enables dispatch-serializing LFENCE was not checked.
- Windows numbers logical processors so that 2k and 2k+1 share a core.

```powershell
Get-CimInstance -ClassName Win32_OptionalFeature | Where-Object Name -match 'Hypervisor|VirtualMachine'
Get-CimInstance -Namespace root\Microsoft\Windows\DeviceGuard -ClassName Win32_DeviceGuard |
  Select-Object VirtualizationBasedSecurityStatus, SecurityServicesRunning
```

## CPU security features observed 2026-12-07

Read from Windows for [R25](research/security/application.md#shared-hardware-leaks-on-the-workstation-r25-r26-i19).
Windows runs under Hyper-V (see above), so CPUID shows what the
hypervisor passes on, which may differ from bare metal.

- CPUID leaf 1 reports family 19h, model 21h, stepping 2.
- The microcode revision Windows loaded is `0x0a201205`
  (`HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0`, value
  `Update Revision`, little-endian). Linux v7.3 requires at least
  `0x0a201211` on this model and stepping before it treats VERW as a TSA
  mitigation. The firmware is ASUS version 2604 of 2022-02-25; AMD lists
  the TSA fix for this CPU in ComboAM4v2PI 1.2.0.E (2025-01-22) and the
  Inception microcode in 1.2.0.B (2023-08-25). The revision applies to
  the environment that loaded it: Linux can load newer microcode from its
  firmware package early at boot (tag 20260309 holds `0x0a201211` for
  this model and stepping), while a probe booted from the firmware runs
  on whatever the firmware loaded. Each timed run should record its own
  revision.
- CPUID leaf 8000_001Dh: L1 data and instruction caches 32 KiB, 8-way,
  64 sets; L2 512 KiB, 8-way, 1,024 sets; L3 96 MiB, 16-way, 98,304 sets
  of 64-byte lines, shared by 16 threads. Two threads per core.
- CPUID leaf 7 sets the Platform QoS monitoring and enforcement bits, but
  leaves 10h, Fh and 8000_0020h return zero, so the allocation masks and
  bandwidth limits are not visible here.
- Speculation controls (CPUID 8000_0008h EBX `0x3112d215`): IBPB, IBRS,
  STIBP, SSBD and PSFD are reported, and so is the "STIBP always on"
  preference. CPUID 8000_0021h EAX is `0x00000001`: no Automatic IBRS,
  and neither `SBPB` nor `IBPB_BRTYPE` is advertised. That says nothing
  about the microcode: on bare-metal family 19h, Linux v7.3 recognises
  the IBPB extension against Inception by trying an SBPB write to
  `PRED_CMD` (`arch/x86/kernel/cpu/amd.c`), and in a guest it uses what
  the hypervisor advertises. Whether `0x0a201205` carries the extension
  is unknown.
- CPUID leaf 7 reports the CET shadow stack but not PKU. Whether PKU is
  absent or hidden by the hypervisor was not checked; compiler tables
  list it for Zen 3.
- *Bare metal, 2026-12-07 evening* (boundary probe,
  [results](experiments/boundary-probe/README.md#mitigation-rows-on-bare-metal-with-the-tsa-microcode-2026-12-07-r25)):
  CPUID 8000_0008h EBX reads `0x111ef657` and 8000_0021h EAX
  `0x0000004d`, both unchanged by loading `0x0a201211`. An SBPB write to
  `PRED_CMD` faults on the firmware's `0x0a201205` and is accepted on
  `0x0a201211`, so by Linux v7.3's test only the newer revision carries
  the IBPB extension against Inception. The load on one SMT thread
  changed its sibling's reported revision too.

The CPUID values come from [`scripts/cpuid-features.rs`](scripts/cpuid-features.rs),
which prints the leaves and subleaves above; rerun it on bare metal to
compare with Hyper-V.

```powershell
rustc -O --edition 2021 scripts/cpuid-features.rs -o $env:TEMP\cpuid-features.exe
& $env:TEMP\cpuid-features.exe
Get-ItemProperty 'HKLM:\HARDWARE\DESCRIPTION\System\CentralProcessor\0' -Name 'Update Revision'
Get-CimInstance Win32_BIOS | Select-Object SMBIOSBIOSVersion, ReleaseDate
```

## PCI topology and DMA isolation

Observed 2026-12-04 from Windows device properties. Each device's first
location path gives its route from the root complex.

| Device | Route | Shares the route with |
| --- | --- | --- |
| WD_BLACK SN850 (NVMe) | CPU root port `00:01.1` | nothing |
| RTX 3070 Ti, function 0 | CPU root port `00:03.1` | its HD Audio controller, function 1 |
| Intel I225-V | root port `00:01.2`, then the B550 chipset's bridges | the chipset's AMD USB and SATA AHCI controllers |

Windows reported no `DEVPKEY_PciDevice` ATS, ACS or SR-IOV properties for
any PCI device, and it does not expose the FLR capability bit. Whether the
devices cache translations (ATS), whether the chipset ports isolate peer
traffic (ACS), and which devices support FLR were therefore observed from
Linux instead.

**Observed 2026-12-07 from Ubuntu 26.04.1 (Linux 7.0) on bare metal**
(`lspci -vvv`, `/sys/kernel/iommu_groups`; AMD IOMMU on, interrupt
remapping enabled). The SN850, the RTX 3070 Ti and the I225-V all
advertise FLR, and none has an ATS or PASID capability. The CPU root
ports have ACS; the B550 chipset's switch ports have none. Linux
therefore gives the SN850 a group of its own (14), the GPU a group with
its audio function (16), and puts the I225-V in one group (15) with the
chipset's USB and SATA controllers and the switch's ports. The CPU's own
USB controller (`09:00.3`) is alone in group 20.
[Device table](experiments/boundary-probe/README.md#bare-metal-run-on-2026-12-07) ·
[Why they matter](research/isolation/device-recovery.md#amd-iommu-releasing-frames-and-fencing-a-device)

**CPU features on bare metal (2026-12-07).** The CPU reports no PCID
(CPUID leaf 1 ECX bit 17 clear; Linux lists `invpcid` but not `pcid`).
The firmware loads microcode `0x0a201205`; Linux updates it early to
`0x0a201211`. L3 allocation (16 classes of service), memory bandwidth
allocation and L3 monitoring are present (`resctrl`).

```powershell
Get-PnpDevice -PresentOnly | Where-Object InstanceId -like 'PCI\*' | ForEach-Object {
  $p = Get-PnpDeviceProperty -InstanceId $_.InstanceId
  [pscustomobject]@{ Name = $_.FriendlyName
    Path = ($p | Where-Object KeyName -eq 'DEVPKEY_Device_LocationPaths').Data[0]
    Caps = ($p | Where-Object KeyName -match 'Acs|Ats|Sriov').KeyName -join ' ' } }
```
