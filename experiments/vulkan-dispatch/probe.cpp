#define WIN32_LEAN_AND_MEAN
#include <windows.h>

#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cwctype>
#include <string>
#include <tlhelp32.h>
#include <vector>
#include <vulkan/vulkan.h>
#define VKCHECK(expr)                                                          \
  do {                                                                         \
    VkResult err = (expr);                                                     \
    if (err != VK_SUCCESS) {                                                   \
      std::fprintf(stderr, "%s failed %d\n", #expr, int(err));                 \
      std::exit(1);                                                            \
    }                                                                          \
  } while (0)
int main() {
  VkInstanceCreateInfo ici{VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO};
  VkInstance instance;
  VKCHECK(vkCreateInstance(&ici, nullptr, &instance));
  uint32_t n = 0;
  VKCHECK(vkEnumeratePhysicalDevices(instance, &n, nullptr));
  std::vector<VkPhysicalDevice> devices(n);
  VKCHECK(vkEnumeratePhysicalDevices(instance, &n, devices.data()));
  VkPhysicalDevice gpu = VK_NULL_HANDLE;
  for (auto candidate : devices) {
    VkPhysicalDeviceProperties props;
    vkGetPhysicalDeviceProperties(candidate, &props);
    if (props.vendorID == 0x10de && props.deviceID == 0x2482) {
      gpu = candidate;
      std::printf("Device: %s\n", props.deviceName);
    }
  }
  if (!gpu)
    return 2;
  vkGetPhysicalDeviceQueueFamilyProperties(gpu, &n, nullptr);
  std::vector<VkQueueFamilyProperties> qf(n);
  vkGetPhysicalDeviceQueueFamilyProperties(gpu, &n, qf.data());
  uint32_t family = 0;
  while (family < n && !(qf[family].queueFlags & VK_QUEUE_COMPUTE_BIT))
    ++family;
  if (family == n)
    return 3;
  float priority = 1;
  VkDeviceQueueCreateInfo qci{VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO};
  qci.queueFamilyIndex = family;
  qci.queueCount = 1;
  qci.pQueuePriorities = &priority;
  VkDeviceCreateInfo dci{VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO};
  dci.queueCreateInfoCount = 1;
  dci.pQueueCreateInfos = &qci;
  VkDevice dev;
  VKCHECK(vkCreateDevice(gpu, &dci, nullptr, &dev));
  VkQueue queue;
  vkGetDeviceQueue(dev, family, 0, &queue);
  VkBufferCreateInfo bci{VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO};
  bci.size = 4;
  bci.usage = VK_BUFFER_USAGE_STORAGE_BUFFER_BIT;
  VkBuffer buf;
  VKCHECK(vkCreateBuffer(dev, &bci, nullptr, &buf));
  VkMemoryRequirements req;
  vkGetBufferMemoryRequirements(dev, buf, &req);
  VkPhysicalDeviceMemoryProperties mp;
  vkGetPhysicalDeviceMemoryProperties(gpu, &mp);
  VkMemoryAllocateInfo ai{VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO};
  ai.allocationSize = req.size;
  const uint32_t memflags = VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT |
                            VK_MEMORY_PROPERTY_HOST_COHERENT_BIT;
  for (; ai.memoryTypeIndex < mp.memoryTypeCount; ai.memoryTypeIndex++) {
    if ((req.memoryTypeBits & (1u << ai.memoryTypeIndex)) &&
        (mp.memoryTypes[ai.memoryTypeIndex].propertyFlags & memflags) ==
            memflags)
      break;
  }
  if (ai.memoryTypeIndex == mp.memoryTypeCount)
    return 4;
  VkDeviceMemory mem;
  VKCHECK(vkAllocateMemory(dev, &ai, nullptr, &mem));
  VKCHECK(vkBindBufferMemory(dev, buf, mem, 0));
  void *mapped;
  VKCHECK(vkMapMemory(dev, mem, 0, VK_WHOLE_SIZE, 0, &mapped));
  *static_cast<uint32_t *>(mapped) = 0;
  VkDescriptorSetLayoutBinding binding{0, VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1,
                                       VK_SHADER_STAGE_COMPUTE_BIT, nullptr};
  VkDescriptorSetLayoutCreateInfo lci{
      VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO};
  lci.bindingCount = 1;
  lci.pBindings = &binding;
  VkDescriptorSetLayout layout;
  VKCHECK(vkCreateDescriptorSetLayout(dev, &lci, nullptr, &layout));
  VkPipelineLayoutCreateInfo pci{VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO};
  pci.setLayoutCount = 1;
  pci.pSetLayouts = &layout;
  VkPipelineLayout pl;
  VKCHECK(vkCreatePipelineLayout(dev, &pci, nullptr, &pl));
  VkDescriptorPoolSize poolsize{VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1};
  VkDescriptorPoolCreateInfo dpi{VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO};
  dpi.maxSets = 1;
  dpi.poolSizeCount = 1;
  dpi.pPoolSizes = &poolsize;
  VkDescriptorPool pool;
  VKCHECK(vkCreateDescriptorPool(dev, &dpi, nullptr, &pool));
  VkDescriptorSetAllocateInfo dai{
      VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO};
  dai.descriptorSetCount = 1;
  dai.pSetLayouts = &layout;
  dai.descriptorPool = pool;
  VkDescriptorSet ds;
  VKCHECK(vkAllocateDescriptorSets(dev, &dai, &ds));
  VkDescriptorBufferInfo bi{buf, 0, 4};
  VkWriteDescriptorSet wr{VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET};
  wr.dstSet = ds;
  wr.descriptorCount = 1;
  wr.descriptorType = VK_DESCRIPTOR_TYPE_STORAGE_BUFFER;
  wr.pBufferInfo = &bi;
  vkUpdateDescriptorSets(dev, 1, &wr, 0, nullptr);
  std::FILE *f = std::fopen("shader.spv", "rb");
  if (!f)
    return 5;
  std::fseek(f, 0, SEEK_END);
  auto num = std::ftell(f);
  std::rewind(f);
  std::vector<uint32_t> code(num / 4);
  if (std::fread(code.data(), 1, num, f) != size_t(num))
    return 6;
  std::fclose(f);
  VkShaderModuleCreateInfo smi{VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO};
  smi.codeSize = num;
  smi.pCode = code.data();
  VkShaderModule mod;
  VKCHECK(vkCreateShaderModule(dev, &smi, nullptr, &mod));
  VkComputePipelineCreateInfo cpi{
      VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO};
  cpi.stage.sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
  cpi.stage.module = mod;
  cpi.stage.stage = VK_SHADER_STAGE_COMPUTE_BIT;
  cpi.stage.pName = "main";
  cpi.layout = pl;
  VkPipeline pipe;
  VKCHECK(
      vkCreateComputePipelines(dev, VK_NULL_HANDLE, 1, &cpi, nullptr, &pipe));
  VkCommandPoolCreateInfo commandPoolInfo{
      VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO};
  commandPoolInfo.queueFamilyIndex = family;
  VkCommandPool cp;
  VKCHECK(vkCreateCommandPool(dev, &commandPoolInfo, nullptr, &cp));
  VkCommandBufferAllocateInfo cai{
      VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO};
  cai.commandPool = cp;
  cai.commandBufferCount = 1;
  VkCommandBuffer cmd;
  VKCHECK(vkAllocateCommandBuffers(dev, &cai, &cmd));
  VkCommandBufferBeginInfo begin{VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO};
  VKCHECK(vkBeginCommandBuffer(cmd, &begin));
  vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, pipe);
  vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, pl, 0, 1, &ds, 0,
                          nullptr);
  vkCmdDispatch(cmd, 1, 1, 1);
  VkMemoryBarrier bar{VK_STRUCTURE_TYPE_MEMORY_BARRIER};
  bar.srcAccessMask = VK_ACCESS_SHADER_WRITE_BIT;
  bar.dstAccessMask = VK_ACCESS_HOST_READ_BIT;
  vkCmdPipelineBarrier(cmd, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT,
                       VK_PIPELINE_STAGE_HOST_BIT, 0, 1, &bar, 0, nullptr, 0,
                       nullptr);
  VKCHECK(vkEndCommandBuffer(cmd));
  VkSubmitInfo si{VK_STRUCTURE_TYPE_SUBMIT_INFO};
  si.commandBufferCount = 1;
  si.pCommandBuffers = &cmd;
  VKCHECK(vkQueueSubmit(queue, 1, &si, VK_NULL_HANDLE));
  VKCHECK(vkQueueWaitIdle(queue));
  uint32_t result = *static_cast<uint32_t *>(mapped);
  std::printf("Computed %u (expected 42)\n", result);
  auto snap =
      CreateToolhelp32Snapshot(TH32CS_SNAPMODULE, GetCurrentProcessId());
  if (snap == INVALID_HANDLE_VALUE)
    return 7;
  MODULEENTRY32W me{sizeof(MODULEENTRY32W)};
  if (!Module32FirstW(snap, &me))
    return 8;
  do {
    std::wstring name = me.szModule;
    for (auto &c : name)
      c = std::towlower(c);
    if (name.find(L"nv") == 0 || name.find(L"vulkan") != std::wstring::npos) {
      WIN32_FILE_ATTRIBUTE_DATA fad;
      if (!GetFileAttributesExW(me.szExePath, GetFileExInfoStandard, &fad))
        return 9;
      std::printf("%ls %llu %ls\n", me.szModule,
                  ((uint64_t)fad.nFileSizeHigh << 32) | fad.nFileSizeLow,
                  me.szExePath);
    }
  } while (Module32NextW(snap, &me));
  CloseHandle(snap);
  vkDestroyCommandPool(dev, cp, nullptr);
  vkDestroyPipeline(dev, pipe, nullptr);
  vkDestroyShaderModule(dev, mod, nullptr);
  vkDestroyDescriptorPool(dev, pool, nullptr);
  vkDestroyPipelineLayout(dev, pl, nullptr);
  vkDestroyDescriptorSetLayout(dev, layout, nullptr);
  vkUnmapMemory(dev, mem);
  vkDestroyBuffer(dev, buf, nullptr);
  vkFreeMemory(dev, mem, nullptr);
  vkDestroyDevice(dev, nullptr);
  vkDestroyInstance(instance, nullptr);
  return result == 42 ? 0 : 10;
}
