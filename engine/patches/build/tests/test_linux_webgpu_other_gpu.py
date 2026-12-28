from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

REPO = Path(__file__).resolve().parents[4]
NAME = 'chromium-linux-webgpu-other-gpu.patch'
PATCH = REPO / 'engine/patches' / NAME

FIXTURE = r"""
#include <cassert>
#include <cstdint>

#define BUILDFLAG(flag) BUILDFLAG_##flag
#define BUILDFLAG_IS_LINUX 1
#define BUILDFLAG_ENABLE_VULKAN 1

namespace wgpu {
enum class AdapterType { DiscreteGPU, IntegratedGPU, CPU };
enum class BackendType { Vulkan, OpenGLES };
struct AdapterInfo {
  AdapterType adapterType;
  BackendType backendType;
  uint32_t vendorID, deviceID;
};
}
struct VkPhysicalDeviceProperties { uint32_t vendorID, deviceID; };
struct VulkanDeviceQueue {
  VkPhysicalDeviceProperties properties;
  const VkPhysicalDeviceProperties& vk_physical_device_properties() const { return properties; }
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
  bool CopiesSharedImages(const wgpu::AdapterInfo& info) const;
};

@FUNCTION@

int main() {
  using enum wgpu::AdapterType;
  using enum wgpu::BackendType;
  VulkanContextProvider amd{{{0x1002, 0x1900}}};
  SharedContextState drawn_by_amd{&amd}, drawn_without_vulkan{nullptr};
  const WebGPUDecoderImpl vulkan{&drawn_by_amd}, gl{&drawn_without_vulkan};
  assert(!vulkan.CopiesSharedImages({IntegratedGPU, Vulkan, 0x1002, 0x1900}));
  assert(vulkan.CopiesSharedImages({DiscreteGPU, Vulkan, 0x10de, 0x2d19}));
  assert(vulkan.CopiesSharedImages({DiscreteGPU, Vulkan, 0x1002, 0x744c}));
  assert(!vulkan.CopiesSharedImages({DiscreteGPU, OpenGLES, 0x10de, 0}));
  assert(vulkan.CopiesSharedImages({CPU, Vulkan, 0x1ae0, 0xc0de}));
  assert(!gl.CopiesSharedImages({DiscreteGPU, Vulkan, 0x10de, 0x2d19}));
  assert(gl.CopiesSharedImages({CPU, Vulkan, 0x1ae0, 0xc0de}));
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
        start = self.after.index('bool WebGPUDecoderImpl::CopiesSharedImages(')
        function = self.after[start:self.after.index('\n}\n', start) + 3]
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'adapter.cc'
            path.write_text(FIXTURE.replace('@FUNCTION@', function))
            binary = Path(directory) / 'adapter'
            subprocess.run([compiler, '-std=c++20', '-Wall', '-Werror', '-UNDEBUG', path, '-o', binary], check=True)
            subprocess.run([binary], check=True)

    def test_the_answer_decides_how_a_canvas_reaches_the_page(self):
        self.assertIn('DeviceMetadata{CopiesSharedImages(info), info.backendType}', self.after)
        self.assertIn('  if (it->second.copies_shared_images) {\n'
                      '    representation_and_access = AssociateMailboxUsingSkiaFallback(', self.after)


if __name__ == '__main__':
    unittest.main()
