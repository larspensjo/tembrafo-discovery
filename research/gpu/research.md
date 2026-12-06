# Vulkan driver reuse and CPU/GPU scheduling

## What a GeForce driver needs from the OS

Vulkan gives an application a standard way to create resources, submit graphics
or compute work, and learn when it finishes. The loader connects the application
to an installable client driver (ICD). Below that interface, the driver relies
on OS services to manage memory and submit work to the device. Presenting an
image on screen adds a platform-specific surface and swapchain. A compute
dispatch or offscreen render can run before a window system exists.
[Khronos loader and driver interface](https://github.com/KhronosGroup/Vulkan-Loader/blob/main/docs/LoaderDriverInterface.md) ·
[Vulkan window system integration](https://docs.vulkan.org/spec/latest/chapters/VK_KHR_surface/wsi.html)

| Existing stack | What it provides | What reuse requires |
| --- | --- | --- |
| NVIDIA vendor driver | NVIDIA's Vulkan implementation and hardware support. The Linux release exposes kernel-module source for Turing and later GPUs, including the RTX 3070 Ti. | Linux-specific kernel interfaces, matching user-space components and matching GPU System Processor (GSP) firmware. Some kernel code is OS-independent. The Windows package depends on WDDM, including its graphics memory manager and scheduler. [NVIDIA module architecture and supported devices](https://github.com/NVIDIA/open-gpu-kernel-modules) · [Microsoft WDDM architecture](https://learn.microsoft.com/en-us/windows-hardware/drivers/display/windows-vista-and-later-display-driver-model-architecture) |
| Mesa NVK with Nouveau | An open Vulkan implementation and shader compiler for supported NVIDIA hardware. Mesa reports Vulkan 1.4 conformance for supported GPUs and a Linux 6.6 minimum. | A native port must provide the underlying device services. Nouveau creates a GPU address space, maps buffers into it and submits commands with synchronization. Device initialization and recovery also need an owner. [Mesa NVK](https://docs.mesa3d.org/drivers/nvk.html) · [Nouveau driver interface](https://docs.kernel.org/6.7/gpu/driver-uapi.html) |
| Mesa Venus over virtio-gpu | A guest Vulkan driver serializes commands for a renderer on a host that owns the physical GPU. Mesa lists the proprietary NVIDIA Linux driver among the tested hosts. | The guest needs the Venus transport and host-visible memory support. The renderer has driver-specific memory-mapping requirements. Check the GPU, driver, kernel and hypervisor combination. [Mesa Venus requirements](https://docs.mesa3d.org/drivers/venus.html) · [QEMU virtio-gpu backends](https://www.qemu.org/docs/master/system/devices/virtio/virtio-gpu.html) |

## Prior work on placing and sharing computation

**StarPU answers the application-level question.** A program describes tasks,
the buffers they read or write, and the implementations available for each kind
of processor. The runtime schedules ready tasks and can keep intermediate data
on an accelerator. Augonnet et al. compared placement policies on blocked
matrix operations. For small LU factorizations using three CPU workers and a
Quadro FX5800, predicting worker finish times roughly halved execution time
relative to simpler scheduling. With the slower FX4600, greedy placement came
close. The result depends on the workload and relative device speeds.
[StarPU study, §4.2 and Figure 2](https://people.bordeaux.inria.fr/gaupy/ressources/teachings/2021/algo_hpc/articles-2021/starpu.pdf) ·
[StarPU task and data model](https://starpu.gitlabpages.inria.fr/features.html)

**PTask asks what the OS gains by seeing the work.** Rossbach et al. connected
GPU operations in a dataflow graph, letting adjacent stages share buffers and
overlap transfers with computation. On a Core 2 Quad and GTX 580, their
Windows 7 gesture pipeline processed 154 frames/s from an unconstrained input,
versus 138 for a hand-coded GPU pipeline. Both sustained the camera's 30 frames/s.
Their Linux scheduling experiment accounted for GPU time at dispatch boundaries
in cooperating applications. Clients could bypass the prototype, which limited
its ability to enforce fairness. This matters if ordinary Vulkan applications
and OS-scheduled jobs use the same GPU.
[PTask, §§5.2–6.1 and Table 2](https://www.microsoft.com/en-us/research/wp-content/uploads/2011/10/sosp11rossbach.pdf)

Vulkan compute accepts shaders in SPIR-V, a binary intermediate representation
that the driver can compile for the selected device. A Vulkan queue describes
the work it accepts. The mapping from queues to hardware engines is
implementation-defined, so counting queues cannot establish independent
execution or a bound on how long graphics must wait for compute.
[Khronos SPIR-V guide](https://docs.vulkan.org/guide/latest/what_is_spirv.html) ·
[Khronos queue guide](https://docs.vulkan.org/guide/latest/queues.html)

## Rust kernels and automatic device selection

Holk et al. (2013) marked Rust functions with `#[kernel]` and compiled them
to NVIDIA PTX. On a GeForce GTX 460, execution times for four numerical
kernels were generally close to hand-written OpenCL. They measured transfers
separately and found that their Rust host library unnecessarily uploaded
output buffers. Comparable kernel times can still yield different call times.
[Holk et al., §§III–V, Figs. 7–8](https://theincredibleholk.org/papers/hips2013.pdf)

Rust GPU's matrix multiply example compiles a Rust shader to SPIR-V and
dispatches it through `wgpu`. For CPU tests and debugging, conditional
compilation removes the shader attributes and a harness calls the same
function over the dispatch grid. Rust's experimental nightly offload API
uses `#[offload_kernel]` to generate host and device definitions and
`offload!` to launch a kernel.
[Rust GPU worked example](https://rust-gpu.github.io/blog/optimizing-matmul/) ·
[Rust offload API and launch example](https://doc.rust-lang.org/core/offload/index.html)

The closest precedent for sharing one elementwise calculation is `krnl`.
Its vector example marks the kernel function with `#[kernel]` and the
per-element parameters with `#[item]`. When both buffers are host slices,
the caller iterates over them and calls the same `saxpy_impl` helper as the
GPU kernel. Buffer location determines which path the example takes.
`krnlc` uses Rust GPU's `spirv-builder` to compile the device code for
Vulkan 1.2 devices. [krnl compiler and example](https://github.com/charles-r-earp/krnl#krnlc)

Standalone SkePU 1 trains a predictor offline on the deployment machine.
At each call it selects a backend using context such as operand size. The
StarPU-integrated version delegates that choice to StarPU's runtime.
SkePU's containers track valid device copies and can defer a transfer until
the CPU reads a result. An ordinary Rust slice exposes its elements to the
caller as soon as the borrow ends.
[SkePU execution plans and containers](https://www.ida.liu.se/labs/pelab/skepu/skepu1/)

## Local hardware observation

On 2026-11-29 the Windows development machine reported a Ryzen 7 5800X3D and
a discrete GeForce RTX 3070 Ti (PCI vendor `10de`, device `2482`, 8192 MiB).
NVIDIA driver 621.24 advertised Vulkan device API 1.4.357. One queue family
advertised graphics and compute, and another advertised compute without
graphics. These are capability queries. Dispatch cost, overlap with graphics,
and behavior on other operating systems remain unmeasured.

```powershell
nvidia-smi --query-gpu=name,driver_version,memory.total --format=csv
vulkaninfo --summary
vulkaninfo | Select-String -Pattern 'queueCount|queueFlags'
```

## How much driver does one operation need?

| Capability | Host responsibility and open evidence |
| --- | --- |
| Discovery and boot console | Enumerate PCI, then preserve the firmware framebuffer mapping for CPU drawing. |
| One native dispatch | Initialize the device and firmware, map command and data buffers, control DMA and observe completion. A trusted single client can poll. Cross-client protection adds address-space and device-access constraints. |
| Standard Vulkan | Provide an ICD, shader compilation, synchronization and resource lifetime handling. The [reproduced Windows dispatch](../../experiments/vulkan-dispatch/README.md) exercises one operation. |
| Several clients | Isolate GPU mappings, account for work and establish which submissions the scheduler can delay or preempt. Compare foreground frame time during long and short background dispatches. Determine the hardware preemption granularity and the controls exposed by each driver. |
| Desktop presentation | Own modesetting, scanout buffers, compositor and window-system integration. Test mode changes separately from rendering. |
| Recovery and power | Bound reset scope, establish when DMA has stopped, and restore service to unaffected clients. Identify who controls clocks and power states. |

For each candidate, inventory privileged host operations, firmware trust and
release coupling. A driver VM places the physical driver and its OS behind a
protocol, while the hypervisor still owns device assignment and DMA isolation.
LeVasseur et al. demonstrated this reuse pattern with existing drivers.
[OSDI 2004 paper](https://www.usenix.org/legacy/event/osdi04/tech/full_papers/levasseur/levasseur.pdf)

**Device discovery and boot graphics.** Tembrafo could read the PCI vendor and
device IDs with its PCI support. If UEFI exposes a linear framebuffer on this
card, the bootloader can pass its address, dimensions, stride and pixel format
to the kernel. The CPU can then draw into the existing display mode. Both
operations require **zero bytes of NVIDIA driver software in the OS image**.
Submitting a program to the GPU's compute engines is a separate capability.
[PCI device resources](https://docs.kernel.org/PCI/sysfs-pci.html) ·
[UEFI Graphics Output Protocol](https://uefi.org/specs/UEFI/2.10/12_Protocols_Console_Support.html#graphics-output-protocol)

**One Vulkan compute dispatch on the stock Windows driver.** On the PC above,
a headless 64-bit process selected PCI device `10de:2482`, dispatched one
shader invocation that wrote 42 to a storage buffer initialized to zero, and
read back 42 after a compute-to-host barrier and queue completion. The test
used a precompiled SPIR-V shader and disabled implicit Vulkan layers. A Win32
module snapshot taken before destroying the device showed the following files.
Sizes are logical file lengths on disk.

| Scope on driver 621.24 | Size |
| --- | ---: |
| Active display-driver package directory, sum of 221 files | 2.87 GiB |
| Active kernel driver, `nvlddmkm.sys` | 97.5 MiB |
| Package DLLs present in the process, `nvoglv64.dll`, `nvgpucomp64.dll`, `nvrtum64.dll` | 40.5 + 110.5 + 44.4 MiB |
| Kernel file plus those three DLLs | 293.0 MiB |

The driver service's `ImagePath` identified the active package directory.
The process also mapped `vulkan-1.dll` (1.6 MiB) and `nvspcap64.dll`
(1.4 MiB) from the system directory. The 293.0 MiB subtotal identifies four
files in a working installation. Establishing a minimum installation would
require checking which components can be omitted and which additional files
or services the driver uses outside the process. Resident memory and VRAM
usage require separate measurements.

**A smaller native compute implementation.** tinygrad v0.14.0 has a direct
PCI backend for NVIDIA compute. Its compute backend (`ops_nv.py`, 848 physical
lines), device setup (`nvdev.py`, 163) and hardware/firmware interface
(`ip.py`, 661) total 1,672 lines, 106,837 source bytes. This count includes
blank lines and comments and covers those three files only. The backend uses
shared PCI and memory-management code, generated hardware definitions,
compiler or precompiled program support, and a Python runtime. It supplies
compute for tinygrad. Standard Vulkan, display management and multi-client
isolation would add separate requirements for Tembrafo.
[Runtime interfaces](https://docs.tinygrad.org/runtime/) ·
[Compute backend](https://github.com/tinygrad/tinygrad/blob/v0.14.0/tinygrad/runtime/ops_nv.py) ·
[Device setup](https://github.com/tinygrad/tinygrad/blob/v0.14.0/tinygrad/runtime/support/nv/nvdev.py) ·
[Firmware interface](https://github.com/tinygrad/tinygrad/blob/v0.14.0/tinygrad/runtime/support/nv/ip.py)

That release selects three NVIDIA 570.144 firmware files for the GA10x Ampere
path. In the 20251125 Linux firmware archive, the GSP file is 63,571,696 bytes
and the two boot files are 61,304 and 24,684 bytes, totaling 60.7 MiB
uncompressed. The main file's SHA-256 matched the digest in tinygrad. Its
ELF `.fwimage` section alone is 63,541,248 bytes (60.6 MiB). These figures
describe this firmware revision and backend. The local GPU test above used
Windows Vulkan. The direct PCI backend was inspected from source.
[Versioned firmware files](https://gitlab.com/kernel-firmware/linux-firmware/-/tree/20251125/nvidia/ga102/gsp) ·
[NVIDIA firmware provenance](https://kernel.googlesource.com/pub/scm/linux/kernel/git/firmware/linux-firmware/+/refs/tags/20251125/WHENCE)

The 60.7 MiB is specific to tinygrad's firmware path. Nouveau developers
document an older firmware path for Turing and Ampere and report generally
running conformance tests on GSP. Support and performance for NVK on this
particular card with the older firmware remain open. A universal GSP size
floor would require stronger evidence. [Nouveau developer's change rationale](https://www.mail-archive.com/dri-devel@lists.freedesktop.org/msg555697.html)

To reproduce the source counts and archive sizes in PowerShell, run the first
loop in a tinygrad v0.14.0 checkout with LF line endings. The second loop
queries the versioned archive metadata and requires network access.

```powershell
foreach ($file in 'runtime/ops_nv.py','runtime/support/nv/nvdev.py','runtime/support/nv/ip.py') {
    $source = Get-Item "tinygrad/$file"
    [pscustomobject]@{ File=$file; Lines=[IO.File]::ReadAllLines($source.FullName).Count; Bytes=$source.Length }
}
foreach ($image in 'gsp','booter_load','bootloader') {
    $url = "https://gitlab.com/api/v4/projects/kernel-firmware%2Flinux-firmware/repository/files/nvidia%2Fga102%2Fgsp%2F$image-570.144.bin?ref=20251125"
    $headers = (Invoke-WebRequest -Method Head -Uri $url).Headers
    [pscustomobject]@{ Image=$image; Bytes=$headers['X-Gitlab-Size']; SHA256=$headers['X-Gitlab-Content-Sha256'] }
}
```
