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
traffic (ACS), and which devices support FLR therefore remain unobserved.
On the planned Linux setup, `lspci -vvv` and `/sys/kernel/iommu_groups`
would show them. [Why they matter](research/isolation/device-recovery.md#amd-iommu-releasing-frames-and-fencing-a-device)

```powershell
Get-PnpDevice -PresentOnly | Where-Object InstanceId -like 'PCI\*' | ForEach-Object {
  $p = Get-PnpDeviceProperty -InstanceId $_.InstanceId
  [pscustomobject]@{ Name = $_.FriendlyName
    Path = ($p | Where-Object KeyName -eq 'DEVPKEY_Device_LocationPaths').Data[0]
    Caps = ($p | Where-Object KeyName -match 'Acs|Ats|Sriov').KeyName -join ' ' } }
```
