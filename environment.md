# Development workstation

Inventory checked 2026-11-30 using Windows CIM and the [GPU observation](research/gpu/research.md#local-hardware-observation).

| Component | Observation |
| --- | --- |
| OS and virtualization | Windows 11 Home build 26300. CIM reports a hypervisor present. WSL lists no installed distributions. A bootable guest configuration still needs testing. |
| CPU and board | Ryzen 7 5800X3D, ASUS ROG STRIX B550-F GAMING |
| Memory | Two 16 GiB modules, configured speed reported as 2666 |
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

For a custom x86 guest, QEMU on Windows can use WHPX if the Windows
Hypervisor Platform feature is enabled. QEMU was absent from PATH during the
inventory. Verify the installed features and boot a guest before relying on
accelerated timings. [QEMU Windows host requirements](https://www.qemu.org/docs/master/system/whpx.html)
