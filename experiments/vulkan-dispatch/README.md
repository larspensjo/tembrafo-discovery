# One headless Vulkan dispatch (I15)

Which NVIDIA files are visible when one compute shader runs on the workstation?
The probe selects the RTX 3070 Ti by PCI ID, initializes a coherent host-visible
storage buffer to zero, dispatches one invocation and checks for 42 after a
barrier and queue completion. Before teardown, it enumerates process modules
with Win32 Tool Help and reports disk lengths for names beginning with nv or
containing vulkan. The kernel driver is measured separately.

From this directory on 64-bit Windows with Visual Studio 2022 C++ tools, CMake
and the Vulkan SDK (including glslc), run in PowerShell:

```powershell
cmake -S . -B build -G "Visual Studio 17 2022" -A x64
cmake --build build --config Release
Push-Location build
try {
    $priorLayers = $env:VK_LOADER_LAYERS_DISABLE
    $env:VK_LOADER_LAYERS_DISABLE = '~implicit~'
    .\Release\probe.exe
} finally {
    $env:VK_LOADER_LAYERS_DISABLE = $priorLayers
    Pop-Location
}
```

On 2026-11-29 the kernel driver and three package DLLs totaled 293.0 MiB on
driver 621.24. The snapshot measures file lengths and misses transient loads,
firmware and dependencies used by other processes. A minimum installation,
resident bytes and the cost of porting the driver each need different evidence.
On 2026-11-30 the recovered probe built with MSVC 19.44 and Vulkan SDK
1.4.328.1, returned 42, and reproduced the three package DLL lengths. The
first build caught a Windows header ordering error. Separate authoring and
verification times were untracked.
[Hardware and individual file sizes](../../research/gpu/research.md#how-much-driver-does-one-operation-need)
