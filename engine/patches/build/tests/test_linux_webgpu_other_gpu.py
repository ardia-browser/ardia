from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

REPO = Path(__file__).resolve().parents[4]
NAME = 'chromium-linux-webgpu-other-gpu.patch'
PATCH = REPO / 'engine/patches' / NAME

FIXTURE = r"""
#include <algorithm>
#include <array>
#include <cassert>
#include <cstdint>

#define BUILDFLAG(flag) BUILDFLAG_##flag
#define BUILDFLAG_IS_LINUX 1

namespace dawn::native::vulkan {
struct AdapterPropertiesVulkanUUIDs {
  std::array<uint8_t, 16> deviceUUID{0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1};
  std::array<uint8_t, 16> driverUUID{0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3};
};
}

namespace wgpu {
enum class AdapterType { DiscreteGPU, IntegratedGPU, CPU };
enum class BackendType { Vulkan, OpenGLES };
enum class FeatureName { AdapterPropertiesVk };
struct AdapterInfo {
  dawn::native::vulkan::AdapterPropertiesVulkanUUIDs* nextInChain = nullptr;
  AdapterType adapterType;
  BackendType backendType;
};
struct Adapter {
  AdapterType type;
  BackendType backend;
  uint8_t device, driver;
  bool has_ids;
  bool HasFeature(FeatureName) const { return backend == BackendType::Vulkan && has_ids; }
  void GetInfo(AdapterInfo* info) const {
    info->adapterType = type;
    info->backendType = backend;
    if (info->nextInChain) {
      *info->nextInChain = {};
      info->nextInChain->deviceUUID.back() = device;
      info->nextInChain->driverUUID.back() = driver;
    }
  }
};
}
void ChainStruct(wgpu::AdapterInfo& info, dawn::native::vulkan::AdapterPropertiesVulkanUUIDs* ids) {
  info.nextInChain = ids;
}
enum VkStructureType {
  VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_ID_PROPERTIES,
  VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2
};
struct VkPhysicalDeviceIDProperties {
  VkStructureType sType;
  uint8_t deviceUUID[16], driverUUID[16];
};
struct VkPhysicalDeviceProperties2 { VkStructureType sType; VkPhysicalDeviceIDProperties* pNext; };
void vkGetPhysicalDeviceProperties2(int device, VkPhysicalDeviceProperties2* properties) {
  assert(properties->sType == VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2);
  assert(properties->pNext->sType == VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_ID_PROPERTIES);
  properties->pNext->deviceUUID[15] = device;
  properties->pNext->driverUUID[15] = 3;
}
struct VulkanDeviceQueue {
  int GetVulkanPhysicalDevice() const { return 1; }
};
struct VulkanContextProvider {
  VulkanDeviceQueue queue;
  VulkanDeviceQueue* GetDeviceQueue() { return &queue; }
};
struct SharedContextState {
  VulkanContextProvider* provider;
  VulkanContextProvider* vk_context_provider() const { return provider; }
};
struct WebGPUDecoderImpl {
  SharedContextState* shared_context_state_;
  struct DeviceMetadata { bool copies_shared_images; wgpu::BackendType backendType; };
  DeviceMetadata GetDeviceMetadata(const wgpu::Adapter& adapter) const;
};

@FUNCTION@

int main() {
  using enum wgpu::AdapterType;
  using enum wgpu::BackendType;
  VulkanContextProvider provider;
  SharedContextState drawn_by_gpu{&provider}, drawn_without_vulkan{nullptr};
  auto check = [](SharedContextState* state, wgpu::AdapterType type, wgpu::BackendType backend) {
    const WebGPUDecoderImpl decoder{state};
    bool needs_import = BUILDFLAG(ENABLE_VULKAN) && state->provider && backend == Vulkan;
    for (uint8_t device : {1, 2}) {
      for (uint8_t driver : {3, 4}) {
        for (bool has_ids : {false, true}) {
          auto metadata = decoder.GetDeviceMetadata({type, backend, device, driver, has_ids});
          bool compatible = has_ids && device == 1 && driver == 3;
          assert(metadata.copies_shared_images == (type == CPU || (needs_import && !compatible)));
          assert(metadata.backendType == backend);
        }
      }
    }
  };
  for (auto* state : {&drawn_by_gpu, &drawn_without_vulkan}) {
    for (auto type : {IntegratedGPU, DiscreteGPU, CPU}) {
      check(state, type, Vulkan);
      check(state, type, OpenGLES);
    }
  }
}
"""


class LinuxWebGpuOtherGpuTests(unittest.TestCase):
    def setUp(self):
        self.after = '\n'.join(line[1:] for line in PATCH.read_text().splitlines()
                               if line.startswith((' ', '+')) and not line.startswith('+++'))

    def test_only_linux_gets_the_patch(self):
        self.assertIn(f'chromium {NAME} linux', (REPO / 'engine/patches/series').read_text().splitlines())

    def test_an_image_is_copied_for_an_adapter_that_does_not_draw_the_window(self):
        compiler = shutil.which('c++') or shutil.which('clang++')
        self.assertIsNotNone(compiler, 'needs a C++ compiler')
        start = self.after.index('WebGPUDecoderImpl::DeviceMetadata WebGPUDecoderImpl::GetDeviceMetadata(')
        function = self.after[start:self.after.index('\n}\n', start) + 3]
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'adapter.cc'
            path.write_text(FIXTURE.replace('@FUNCTION@', function))
            binary = Path(directory) / 'adapter'
            for enabled in (0, 1):
                with self.subTest(vulkan=enabled):
                    subprocess.run([compiler, '-std=c++20', '-Wall', '-Werror', '-UNDEBUG',
                                    f'-DBUILDFLAG_ENABLE_VULKAN={enabled}', path, '-o', binary], check=True)
                    subprocess.run([binary], check=True)

    def test_the_answer_decides_how_a_canvas_reaches_the_page(self):
        self.assertIn('GetDeviceMetadata(adapter_obj)', self.after)
        self.assertIn('  if (it->second.copies_shared_images) {\n'
                      '    representation_and_access = AssociateMailboxUsingSkiaFallback(', self.after)


if __name__ == '__main__':
    unittest.main()
