from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

PATCHES = Path(__file__).resolve().parents[2]
NAME = 'chromium-linux-vulkan-dma-buf-import.patch'

FIXTURE = r"""
#include <cassert>
#include <cstdint>
#include <initializer_list>

using VkExternalMemoryHandleTypeFlags = uint32_t;
enum VkExternalMemoryHandleTypeFlagBits {
  VK_EXTERNAL_MEMORY_HANDLE_TYPE_DMA_BUF_BIT_EXT = 0x200,
  VK_EXTERNAL_MEMORY_HANDLE_TYPE_OPAQUE_FD_BIT = 1,
};
constexpr int VK_SUCCESS = 0;

int main() {
  constexpr uint32_t dma = VK_EXTERNAL_MEMORY_HANDLE_TYPE_DMA_BUF_BIT_EXT;
  constexpr uint32_t opaque = VK_EXTERNAL_MEMORY_HANDLE_TYPE_OPAQUE_FD_BIT;
  for (int vk_result : {VK_SUCCESS, -11}) {
    for (uint32_t types : {dma, dma | opaque, opaque, 0u}) {
      struct { uint32_t compatibleHandleTypes; } external_memory_properties{types};
      struct { uint32_t handleTypes; } export_memory_info{};
      struct { const void* pNext; VkExternalMemoryHandleTypeFlagBits handleType; }
          import_memory_fd_info{nullptr, VK_EXTERNAL_MEMORY_HANDLE_TYPE_DMA_BUF_BIT_EXT};
@CHAIN@
      if (vk_result == VK_SUCCESS && (types & opaque)) {
        assert(import_memory_fd_info.pNext == &export_memory_info);
        assert(export_memory_info.handleTypes == opaque);
      } else {
        assert(import_memory_fd_info.pNext == nullptr);
      }
    }
  }
}
"""


class LinuxVulkanDmaBufImportTests(unittest.TestCase):
    def test_only_linux_gets_the_patch(self):
        self.assertIn(f'chromium {NAME} linux', (PATCHES / 'series').read_text().splitlines())

    def test_import_never_reexports_dma_buf_but_keeps_opaque_fd(self):
        compiler = shutil.which('c++') or shutil.which('clang++')
        self.assertIsNotNone(compiler, 'needs a C++ compiler')
        after = '\n'.join(line[1:] for line in (PATCHES / NAME).read_text().splitlines()
                          if line.startswith((' ', '+')) and not line.startswith('+++'))
        start = after.index('  if (vk_result == VK_SUCCESS)')
        chain = after[start:after.index('\n  }', start) + 4]
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'import.cc'
            path.write_text(FIXTURE.replace('@CHAIN@', chain))
            binary = path.with_suffix('')
            subprocess.run([compiler, '-std=c++20', '-Wall', '-Wsign-conversion', '-Werror', '-UNDEBUG',
                            path, '-o', binary], check=True)
            subprocess.run([binary], check=True)


if __name__ == '__main__':
    unittest.main()
