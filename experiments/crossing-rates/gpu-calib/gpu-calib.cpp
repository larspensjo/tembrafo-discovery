// gpu-calib.cpp - GPU calibration for the crossing rates (R05, R06).
//
// Question: what does the kernel trace (DxgKrnl provider and system calls)
// record per known Vulkan call? The crossing-rate pricing counts DxgKrnl
// QueuePacket, Present and CPU-signal events and divides by Present events
// as frames; this program makes a known number of submits, presents, host
// signals and fence waits so that mapping rests on a measurement.
//
// `gpu-calib drive DIR F` prepares DIR (a scratch folder it creates, with a
// marker file), copies this executable to DIR\bin\gc-<phase>.exe once per
// phase and runs each copy in turn, one process per phase, so that
// `crossings etw DUMP --root-name gc-<phase>.exe --dxg-kinds` counts each
// phase on its own. Phases `init` (first) and `init2` (last) set everything
// up and tear it down without a frame: the baseline the others subtract,
// and a check that it stays stable.
// `gpu-calib PHASE F` runs one phase (what the driver starts).
// `gpu-calib clean DIR` deletes DIR (only a folder this program prepared).
//
// Every frame of a phase (one frame in flight, FIFO present mode, a
// 640 x 360 window):
//   p1        acquire, 1 vkQueueSubmit (clear the image), present, wait fence
//   p4        as p1 with 3 extra vkQueueSubmit calls (each one command
//             buffer holding one pipeline barrier) before the clear
//   p16       as p1 with 15 extra vkQueueSubmit calls
//   batch4    as p1, but the 3 extra command buffers and the clear go in ONE
//             vkQueueSubmit with 4 command buffers
//   sig4      as p1 with 4 host signals of a timeline semaphore
//             (vkSignalSemaphore) before the acquire
//   nopresent 1 vkQueueSubmit (one barrier command buffer) and a fence wait,
//             no acquire, no present (not paced by the display)
// Every phase prints one line: phase, frames, vkQueueSubmit calls, command
// buffers submitted, presents, host signals, fence waits, present mode,
// swapchain images, elapsed time.
//
// Nothing outside DIR is written. Build: see the README's run sheet (CMake,
// MSVC, Vulkan SDK; no shader).
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#define VK_USE_PLATFORM_WIN32_KHR
#include <vulkan/vulkan.h>

#include <algorithm>
#include <chrono>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <string>
#include <vector>

namespace fs = std::filesystem;

#define VKCHECK(expr)                                                          \
  do {                                                                         \
    VkResult err_ = (expr);                                                    \
    if (err_ != VK_SUCCESS) {                                                  \
      std::fprintf(stderr, "gpu-calib: %s failed %d\n", #expr, int(err_));     \
      std::exit(1);                                                            \
    }                                                                          \
  } while (0)

static void fail(int code, const char *what) {
  std::fprintf(stderr, "gpu-calib: %s\n", what);
  std::exit(code);
}

static const char *const PHASES[] = {"init", "p1",     "p4",        "p16",
                                     "batch4", "sig4", "nopresent", "init2"};
static const char *const MARKER = "gpu-calib.marker";
static const uint32_t EXTRA_MAX = 15;

struct Plan {
  uint32_t extraSubmits = 0;  // extra vkQueueSubmit calls per frame
  uint32_t batchedExtras = 0; // extra command buffers in the clear's submit
  uint32_t hostSignals = 0;   // vkSignalSemaphore calls per frame
  bool present = true;        // acquire and present
  bool frames = true;         // false: init phases make no frame
};

static bool planFor(const std::string &p, Plan &out) {
  Plan x;
  if (p == "init" || p == "init2") x.frames = false;
  else if (p == "p1") {}
  else if (p == "p4") x.extraSubmits = 3;
  else if (p == "p16") x.extraSubmits = 15;
  else if (p == "batch4") x.batchedExtras = 3;
  else if (p == "sig4") x.hostSignals = 4;
  else if (p == "nopresent") x.present = false;
  else return false;
  out = x;
  return true;
}

static LRESULT CALLBACK wndProc(HWND h, UINT m, WPARAM w, LPARAM l) {
  if (m == WM_CLOSE) return 0; // the phase ends by itself
  return DefWindowProcW(h, m, w, l);
}

static void pump() {
  MSG msg;
  while (PeekMessageW(&msg, nullptr, 0, 0, PM_REMOVE)) {
    TranslateMessage(&msg);
    DispatchMessageW(&msg);
  }
}

static int runPhase(const std::string &phase, uint32_t frames) {
  Plan plan;
  if (!planFor(phase, plan)) fail(2, "unknown phase");
  if (!plan.frames) frames = 0;
  auto t0 = std::chrono::steady_clock::now();

  // Window.
  HINSTANCE inst = GetModuleHandleW(nullptr);
  WNDCLASSW wc{};
  wc.lpfnWndProc = wndProc;
  wc.hInstance = inst;
  wc.lpszClassName = L"gpu-calib";
  wc.hCursor = LoadCursorW(nullptr, MAKEINTRESOURCEW(32512));
  if (!RegisterClassW(&wc)) fail(3, "RegisterClassW");
  RECT r{0, 0, 640, 360};
  AdjustWindowRect(&r, WS_OVERLAPPEDWINDOW, FALSE);
  std::wstring title = L"gpu-calib " + std::wstring(phase.begin(), phase.end());
  HWND hwnd = CreateWindowW(L"gpu-calib", title.c_str(), WS_OVERLAPPEDWINDOW,
                            CW_USEDEFAULT, CW_USEDEFAULT, r.right - r.left,
                            r.bottom - r.top, nullptr, nullptr, inst, nullptr);
  if (!hwnd) fail(3, "CreateWindowW");
  ShowWindow(hwnd, SW_SHOWNOACTIVATE);
  pump();

  // Instance with the Win32 surface; Vulkan 1.2 for timeline semaphores.
  const char *iext[] = {VK_KHR_SURFACE_EXTENSION_NAME,
                        VK_KHR_WIN32_SURFACE_EXTENSION_NAME};
  VkApplicationInfo app{VK_STRUCTURE_TYPE_APPLICATION_INFO};
  app.apiVersion = VK_API_VERSION_1_2;
  VkInstanceCreateInfo ici{VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO};
  ici.pApplicationInfo = &app;
  ici.enabledExtensionCount = 2;
  ici.ppEnabledExtensionNames = iext;
  VkInstance instance;
  VKCHECK(vkCreateInstance(&ici, nullptr, &instance));
  VkWin32SurfaceCreateInfoKHR sci{VK_STRUCTURE_TYPE_WIN32_SURFACE_CREATE_INFO_KHR};
  sci.hinstance = inst;
  sci.hwnd = hwnd;
  VkSurfaceKHR surface;
  VKCHECK(vkCreateWin32SurfaceKHR(instance, &sci, nullptr, &surface));

  // The RTX 3070 Ti, by PCI ID, and a queue family that draws and presents.
  uint32_t n = 0;
  VKCHECK(vkEnumeratePhysicalDevices(instance, &n, nullptr));
  std::vector<VkPhysicalDevice> devices(n);
  VKCHECK(vkEnumeratePhysicalDevices(instance, &n, devices.data()));
  VkPhysicalDevice gpu = VK_NULL_HANDLE;
  for (auto d : devices) {
    VkPhysicalDeviceProperties p;
    vkGetPhysicalDeviceProperties(d, &p);
    if (p.vendorID == 0x10de && p.deviceID == 0x2482) gpu = d;
  }
  if (!gpu) fail(4, "no device with PCI ID 10de:2482");
  vkGetPhysicalDeviceQueueFamilyProperties(gpu, &n, nullptr);
  std::vector<VkQueueFamilyProperties> qf(n);
  vkGetPhysicalDeviceQueueFamilyProperties(gpu, &n, qf.data());
  uint32_t family = UINT32_MAX;
  for (uint32_t i = 0; i < n && family == UINT32_MAX; ++i) {
    VkBool32 ok = VK_FALSE;
    VKCHECK(vkGetPhysicalDeviceSurfaceSupportKHR(gpu, i, surface, &ok));
    if ((qf[i].queueFlags & VK_QUEUE_GRAPHICS_BIT) && ok) family = i;
  }
  if (family == UINT32_MAX) fail(5, "no queue family that draws and presents");

  VkPhysicalDeviceVulkan12Features f12{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_2_FEATURES};
  f12.timelineSemaphore = VK_TRUE;
  float prio = 1;
  VkDeviceQueueCreateInfo qci{VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO};
  qci.queueFamilyIndex = family;
  qci.queueCount = 1;
  qci.pQueuePriorities = &prio;
  const char *dext[] = {VK_KHR_SWAPCHAIN_EXTENSION_NAME};
  VkDeviceCreateInfo dci{VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO};
  dci.pNext = &f12;
  dci.queueCreateInfoCount = 1;
  dci.pQueueCreateInfos = &qci;
  dci.enabledExtensionCount = 1;
  dci.ppEnabledExtensionNames = dext;
  VkDevice dev;
  VKCHECK(vkCreateDevice(gpu, &dci, nullptr, &dev));
  VkQueue queue;
  vkGetDeviceQueue(dev, family, 0, &queue);

  // Swapchain: FIFO (always supported), transfer destination for the clear.
  VkSurfaceCapabilitiesKHR caps;
  VKCHECK(vkGetPhysicalDeviceSurfaceCapabilitiesKHR(gpu, surface, &caps));
  if (!(caps.supportedUsageFlags & VK_IMAGE_USAGE_TRANSFER_DST_BIT))
    fail(6, "the surface does not allow transfer destination images");
  VKCHECK(vkGetPhysicalDeviceSurfaceFormatsKHR(gpu, surface, &n, nullptr));
  std::vector<VkSurfaceFormatKHR> formats(n);
  VKCHECK(vkGetPhysicalDeviceSurfaceFormatsKHR(gpu, surface, &n, formats.data()));
  VkSurfaceFormatKHR fmt = formats[0];
  for (auto f : formats)
    if (f.format == VK_FORMAT_B8G8R8A8_UNORM) fmt = f;
  VkExtent2D extent = caps.currentExtent;
  if (extent.width == UINT32_MAX) extent = {640, 360};
  uint32_t want = std::max(2u, caps.minImageCount);
  if (caps.maxImageCount && want > caps.maxImageCount) want = caps.maxImageCount;
  VkSwapchainCreateInfoKHR swci{VK_STRUCTURE_TYPE_SWAPCHAIN_CREATE_INFO_KHR};
  swci.surface = surface;
  swci.minImageCount = want;
  swci.imageFormat = fmt.format;
  swci.imageColorSpace = fmt.colorSpace;
  swci.imageExtent = extent;
  swci.imageArrayLayers = 1;
  swci.imageUsage = VK_IMAGE_USAGE_TRANSFER_DST_BIT;
  swci.imageSharingMode = VK_SHARING_MODE_EXCLUSIVE;
  swci.preTransform = caps.currentTransform;
  swci.compositeAlpha = VK_COMPOSITE_ALPHA_OPAQUE_BIT_KHR;
  swci.presentMode = VK_PRESENT_MODE_FIFO_KHR;
  swci.clipped = VK_TRUE;
  VkSwapchainKHR swapchain;
  VKCHECK(vkCreateSwapchainKHR(dev, &swci, nullptr, &swapchain));
  VKCHECK(vkGetSwapchainImagesKHR(dev, swapchain, &n, nullptr));
  std::vector<VkImage> images(n);
  VKCHECK(vkGetSwapchainImagesKHR(dev, swapchain, &n, images.data()));
  const uint32_t imageCount = n;

  // Command buffers, recorded once: one clear per swapchain image, and
  // EXTRA_MAX "extra" buffers that hold one memory barrier each.
  VkCommandPoolCreateInfo cpi{VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO};
  cpi.queueFamilyIndex = family;
  VkCommandPool pool;
  VKCHECK(vkCreateCommandPool(dev, &cpi, nullptr, &pool));
  std::vector<VkCommandBuffer> clears(imageCount), extras(EXTRA_MAX);
  VkCommandBufferAllocateInfo cai{VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO};
  cai.commandPool = pool;
  cai.commandBufferCount = imageCount;
  VKCHECK(vkAllocateCommandBuffers(dev, &cai, clears.data()));
  cai.commandBufferCount = EXTRA_MAX;
  VKCHECK(vkAllocateCommandBuffers(dev, &cai, extras.data()));
  VkCommandBufferBeginInfo begin{VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO};
  VkImageSubresourceRange range{VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
  for (uint32_t i = 0; i < imageCount; ++i) {
    VkCommandBuffer cb = clears[i];
    VKCHECK(vkBeginCommandBuffer(cb, &begin));
    VkImageMemoryBarrier toDst{VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER};
    toDst.srcAccessMask = 0;
    toDst.dstAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
    toDst.oldLayout = VK_IMAGE_LAYOUT_UNDEFINED;
    toDst.newLayout = VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL;
    toDst.srcQueueFamilyIndex = toDst.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    toDst.image = images[i];
    toDst.subresourceRange = range;
    vkCmdPipelineBarrier(cb, VK_PIPELINE_STAGE_TRANSFER_BIT,
                         VK_PIPELINE_STAGE_TRANSFER_BIT, 0, 0, nullptr, 0,
                         nullptr, 1, &toDst);
    VkClearColorValue colour{};
    colour.float32[0] = 0.05f;
    colour.float32[1] = 0.25f + 0.2f * float(i % 2);
    colour.float32[2] = 0.45f;
    colour.float32[3] = 1.0f;
    vkCmdClearColorImage(cb, images[i], VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                         &colour, 1, &range);
    VkImageMemoryBarrier toPresent = toDst;
    toPresent.srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
    toPresent.dstAccessMask = 0;
    toPresent.oldLayout = VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL;
    toPresent.newLayout = VK_IMAGE_LAYOUT_PRESENT_SRC_KHR;
    vkCmdPipelineBarrier(cb, VK_PIPELINE_STAGE_TRANSFER_BIT,
                         VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT, 0, 0, nullptr,
                         0, nullptr, 1, &toPresent);
    VKCHECK(vkEndCommandBuffer(cb));
  }
  // The extras may still be pending from an earlier vkQueueSubmit when they
  // are submitted again (the frame's fence covers only its own submit).
  VkCommandBufferBeginInfo beginShared{VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO};
  beginShared.flags = VK_COMMAND_BUFFER_USAGE_SIMULTANEOUS_USE_BIT;
  for (auto cb : extras) {
    VKCHECK(vkBeginCommandBuffer(cb, &beginShared));
    VkMemoryBarrier mb{VK_STRUCTURE_TYPE_MEMORY_BARRIER};
    mb.srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
    mb.dstAccessMask = VK_ACCESS_TRANSFER_READ_BIT;
    vkCmdPipelineBarrier(cb, VK_PIPELINE_STAGE_TRANSFER_BIT,
                         VK_PIPELINE_STAGE_TRANSFER_BIT, 0, 1, &mb, 0, nullptr,
                         0, nullptr);
    VKCHECK(vkEndCommandBuffer(cb));
  }

  // Synchronisation: one acquire semaphore (reused only after the fence
  // shows its waiting submit finished), one render semaphore per image,
  // one fence, one timeline semaphore for host signals.
  VkSemaphoreCreateInfo semi{VK_STRUCTURE_TYPE_SEMAPHORE_CREATE_INFO};
  VkSemaphore acquired;
  VKCHECK(vkCreateSemaphore(dev, &semi, nullptr, &acquired));
  std::vector<VkSemaphore> rendered(imageCount);
  for (auto &s : rendered) VKCHECK(vkCreateSemaphore(dev, &semi, nullptr, &s));
  VkSemaphoreTypeCreateInfo tci{VK_STRUCTURE_TYPE_SEMAPHORE_TYPE_CREATE_INFO};
  tci.semaphoreType = VK_SEMAPHORE_TYPE_TIMELINE;
  VkSemaphoreCreateInfo tsemi{VK_STRUCTURE_TYPE_SEMAPHORE_CREATE_INFO};
  tsemi.pNext = &tci;
  VkSemaphore timeline;
  VKCHECK(vkCreateSemaphore(dev, &tsemi, nullptr, &timeline));
  VkFenceCreateInfo fci{VK_STRUCTURE_TYPE_FENCE_CREATE_INFO};
  VkFence fence;
  VKCHECK(vkCreateFence(dev, &fci, nullptr, &fence));

  uint64_t submits = 0, buffers = 0, presents = 0, signals = 0, waits = 0;
  uint64_t timelineValue = 0;
  for (uint32_t f = 0; f < frames; ++f) {
    pump();
    for (uint32_t s = 0; s < plan.hostSignals; ++s) {
      VkSemaphoreSignalInfo ssi{VK_STRUCTURE_TYPE_SEMAPHORE_SIGNAL_INFO};
      ssi.semaphore = timeline;
      ssi.value = ++timelineValue;
      VKCHECK(vkSignalSemaphore(dev, &ssi));
      ++signals;
    }
    uint32_t image = 0;
    if (plan.present)
      VKCHECK(vkAcquireNextImageKHR(dev, swapchain, UINT64_MAX, acquired,
                                    VK_NULL_HANDLE, &image));
    for (uint32_t e = 0; e < plan.extraSubmits; ++e) {
      VkSubmitInfo si{VK_STRUCTURE_TYPE_SUBMIT_INFO};
      si.commandBufferCount = 1;
      si.pCommandBuffers = &extras[e];
      VKCHECK(vkQueueSubmit(queue, 1, &si, VK_NULL_HANDLE));
      ++submits;
      ++buffers;
    }
    VkCommandBuffer batch[EXTRA_MAX + 1];
    uint32_t nb = 0;
    for (uint32_t e = 0; e < plan.batchedExtras; ++e) batch[nb++] = extras[e];
    batch[nb++] = plan.present ? clears[image] : extras[0];
    VkPipelineStageFlags stage = VK_PIPELINE_STAGE_TRANSFER_BIT;
    VkSubmitInfo si{VK_STRUCTURE_TYPE_SUBMIT_INFO};
    if (plan.present) {
      si.waitSemaphoreCount = 1;
      si.pWaitSemaphores = &acquired;
      si.pWaitDstStageMask = &stage;
      si.signalSemaphoreCount = 1;
      si.pSignalSemaphores = &rendered[image];
    }
    si.commandBufferCount = nb;
    si.pCommandBuffers = batch;
    VKCHECK(vkQueueSubmit(queue, 1, &si, fence));
    ++submits;
    buffers += nb;
    if (plan.present) {
      VkPresentInfoKHR pi{VK_STRUCTURE_TYPE_PRESENT_INFO_KHR};
      pi.waitSemaphoreCount = 1;
      pi.pWaitSemaphores = &rendered[image];
      pi.swapchainCount = 1;
      pi.pSwapchains = &swapchain;
      pi.pImageIndices = &image;
      VKCHECK(vkQueuePresentKHR(queue, &pi));
      ++presents;
    }
    VKCHECK(vkWaitForFences(dev, 1, &fence, VK_TRUE, UINT64_MAX));
    VKCHECK(vkResetFences(dev, 1, &fence));
    ++waits;
  }
  VKCHECK(vkDeviceWaitIdle(dev));
  double ms = std::chrono::duration<double, std::milli>(
                  std::chrono::steady_clock::now() - t0).count();
  std::printf("phase %s frames %u submits %llu buffers %llu presents %llu "
              "signals %llu waits %llu present_mode fifo images %u "
              "elapsed_ms %.1f\n",
              phase.c_str(), frames, (unsigned long long)submits,
              (unsigned long long)buffers, (unsigned long long)presents,
              (unsigned long long)signals, (unsigned long long)waits,
              imageCount, ms);
  std::fflush(stdout);

  vkDestroyFence(dev, fence, nullptr);
  vkDestroySemaphore(dev, timeline, nullptr);
  for (auto s : rendered) vkDestroySemaphore(dev, s, nullptr);
  vkDestroySemaphore(dev, acquired, nullptr);
  vkDestroyCommandPool(dev, pool, nullptr);
  vkDestroySwapchainKHR(dev, swapchain, nullptr);
  vkDestroyDevice(dev, nullptr);
  vkDestroySurfaceKHR(instance, surface, nullptr);
  vkDestroyInstance(instance, nullptr);
  DestroyWindow(hwnd);
  return 0;
}

static int drive(const fs::path &dir, uint32_t frames) {
  std::error_code ec;
  if (fs::exists(dir) && !fs::exists(dir / MARKER))
    fail(7, "the folder exists and was not made by gpu-calib; refusing");
  fs::create_directories(dir / "bin", ec);
  if (ec) fail(7, "cannot create the folder");
  { std::FILE *m = _wfopen((dir / MARKER).c_str(), L"wb");
    if (!m) fail(7, "cannot write the marker");
    std::fputs("gpu-calib scratch folder\n", m);
    std::fclose(m); }
  wchar_t self[MAX_PATH];
  if (!GetModuleFileNameW(nullptr, self, MAX_PATH)) fail(7, "GetModuleFileNameW");
  for (const char *p : PHASES) {
    fs::path exe = dir / "bin" / (std::string("gc-") + p + ".exe");
    if (!CopyFileW(self, exe.c_str(), FALSE)) fail(7, "cannot copy the executable");
  }
  for (const char *p : PHASES) {
    fs::path exe = dir / "bin" / (std::string("gc-") + p + ".exe");
    std::wstring cmd = L"\"" + exe.wstring() + L"\" " +
                       std::wstring(p, p + std::strlen(p)) + L" " +
                       std::to_wstring(frames);
    STARTUPINFOW si{sizeof(si)};
    PROCESS_INFORMATION pi{};
    if (!CreateProcessW(exe.c_str(), cmd.data(), nullptr, nullptr, TRUE, 0,
                        nullptr, nullptr, &si, &pi))
      fail(8, "CreateProcessW");
    WaitForSingleObject(pi.hProcess, INFINITE);
    DWORD code = 1;
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    if (code != 0) {
      std::fprintf(stderr, "gpu-calib: phase %s failed with %lu\n", p, code);
      return 9;
    }
  }
  std::printf("gpu-calib done: %zu phases, frames = %u\n",
              sizeof(PHASES) / sizeof(PHASES[0]), frames);
  return 0;
}

static int clean(const fs::path &dir) {
  if (!fs::exists(dir / MARKER)) fail(7, "no marker in the folder; refusing to delete");
  std::error_code ec;
  fs::remove_all(dir, ec);
  if (ec) fail(7, "cannot delete the folder");
  return 0;
}

static bool parseCount(const char *s, uint32_t &out) {
  char *end = nullptr;
  unsigned long v = std::strtoul(s, &end, 10);
  if (!*s || *end || v == 0 || v > 100000) return false;
  out = uint32_t(v);
  return true;
}

int main(int argc, char **argv) {
  uint32_t frames = 0;
  if (argc == 4 && std::strcmp(argv[1], "drive") == 0 && parseCount(argv[3], frames))
    return drive(fs::u8path(argv[2]), frames);
  if (argc == 3 && std::strcmp(argv[1], "clean") == 0)
    return clean(fs::u8path(argv[2]));
  Plan plan;
  if (argc == 3 && planFor(argv[1], plan) && parseCount(argv[2], frames))
    return runPhase(argv[1], frames);
  std::fprintf(stderr, "usage: gpu-calib drive DIR F | gpu-calib PHASE F | gpu-calib clean DIR\n");
  return 2;
}
