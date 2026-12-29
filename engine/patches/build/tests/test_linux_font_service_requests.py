from pathlib import Path
import configparser
import re
import shutil
import subprocess
import tempfile
import unittest

REPO = Path(__file__).resolve().parents[4]
SERIES = REPO / 'engine/patches/series'
PINS = REPO / 'engine/patches/build/helium-pins.ini'
COPIED_FROM = '320e043c27115e490236803d38a3bac84239eff5'
SERVICE = 'components/services/font_data/font_data_service_impl.cc'
NEXT_HANDLER = 'void FontDataServiceImpl::LegacyMakeTypeface('
COMPILER = shutil.which('clang++') or shutil.which('g++')

PINNED_HANDLERS = r"""void FontDataServiceImpl::MatchFamilyNameCharacter(
    const std::string& family_name,
    mojom::TypefaceStylePtr style,
    const std::vector<std::string>& bcp47s,
    int32_t character,
    MatchFamilyNameCharacterCallback callback) {
  DCHECK_CALLED_ON_VALID_SEQUENCE(sequence_checker_);
  TRACE_EVENT("fonts", "FontDataServiceImpl::MatchFamilyNameCharacter",
              "family_name", family_name);
  base::UmaHistogramEnumeration("Chrome.FontDataService.InvokedIPC",
                                FontDataServiceIPC::kMatchFamilyNameCharacter);

  // Call the font manager of the browser process to process the proxied match
  // family request.
  SkFontStyle sk_font_style(style->weight, style->width,
                            ConvertToFontStyle(style->slant));

  // Skia passes the language tags as an array of null-terminated c-strings with
  // a count. We transform that to an std::vector<std::string> to pass it over
  // mojo, but have to recreate the same structure before passing it to skia
  // functions again.
  std::vector<const char*> bcp47s_array;
  for (const auto& bcp47 : bcp47s) {
    bcp47s_array.push_back(bcp47.c_str());
  }

  sk_sp<SkTypeface> typeface = font_manager_->matchFamilyStyleCharacter(
      family_name.c_str(), sk_font_style, bcp47s_array.data(), bcp47s.size(),
      character);

  std::move(callback).Run(
      CreateMatchFamilyNameResult(typeface, family_name, sk_font_style));
}

void FontDataServiceImpl::GetAllFamilyNames(
    GetAllFamilyNamesCallback callback) {
  DCHECK_CALLED_ON_VALID_SEQUENCE(sequence_checker_);
  TRACE_EVENT("fonts", "FontDataServiceImpl::GetAllFamilyNames");
  base::UmaHistogramEnumeration("Chrome.FontDataService.InvokedIPC",
                                FontDataServiceIPC::kGetAllFamilyNames);

  int family_count = font_manager_->countFamilies();
  std::vector<std::string> result;
  result.reserve(family_count);

  for (int i = 0; i < family_count; ++i) {
    SkString out;
    font_manager_->getFamilyName(i, &out);
    result.emplace_back(out.begin(), out.end());
  }

  std::move(callback).Run(std::move(result));
}

void FontDataServiceImpl::LegacyMakeTypeface(
"""

STAND_INS = r"""#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <functional>
#include <memory>
#include <string>
#include <utility>
#include <vector>

#define BUILDFLAG(flag) (flag)
#define IS_LINUX 1
#define IS_WIN 0
#define IS_CHROMEOS 0
#define DCHECK_CALLED_ON_VALID_SEQUENCE(checker)
#define TRACE_EVENT(...)

template <class T>
using sk_sp = std::shared_ptr<T>;
using SkString = std::string;
struct SkTypeface {};
struct SkFontStyle {
  SkFontStyle(int, int, int) {}
};

[[noreturn]] static void NotImplemented(const char* method) {
  std::fprintf(stderr, "SkFontMgr_FCI::%s: Not implemented.", method);
  std::abort();
}

struct SkFontMgr {
  int countFamilies() const { NotImplemented("onCountFamilies"); }
  void getFamilyName(int, SkString*) const { NotImplemented("onGetFamilyName"); }
  sk_sp<SkTypeface> matchFamilyStyleCharacter(const char*, const SkFontStyle&, const char**, int, int32_t) const {
    NotImplemented("onMatchFamilyStyleCharacter");
  }
};

namespace base {
template <class T>
void UmaHistogramEnumeration(const char*, T) {}
}

namespace mojom {
struct TypefaceStyle {
  int weight = 400;
  int width = 5;
  int slant = 0;
};
using TypefaceStylePtr = std::unique_ptr<TypefaceStyle>;
struct MatchFamilyNameResult {};
using MatchFamilyNameResultPtr = std::unique_ptr<MatchFamilyNameResult>;
}

enum class FontDataServiceIPC { kMatchFamilyNameCharacter, kGetAllFamilyNames };
static int ConvertToFontStyle(int slant) { return slant; }

template <class Argument>
struct OnceCallback {
  template <class Reply>
  OnceCallback(Reply run) : reply(run) {}
  std::function<void(Argument)> reply;
  void Run(Argument argument) { reply(std::move(argument)); }
};
using MatchFamilyNameCharacterCallback = OnceCallback<mojom::MatchFamilyNameResultPtr>;
using GetAllFamilyNamesCallback = OnceCallback<const std::vector<std::string>&>;

struct FontDataServiceImpl {
  void MatchFamilyNameCharacter(const std::string& family_name, mojom::TypefaceStylePtr style,
                                const std::vector<std::string>& bcp47s, int32_t character,
                                MatchFamilyNameCharacterCallback callback);
  void GetAllFamilyNames(GetAllFamilyNamesCallback callback);
  mojom::MatchFamilyNameResultPtr CreateMatchFamilyNameResult(sk_sp<SkTypeface> typeface, const std::string&,
                                                              const SkFontStyle&) {
    return typeface ? std::make_unique<mojom::MatchFamilyNameResult>() : nullptr;
  }
  SkFontMgr fonts;
  SkFontMgr* font_manager_ = &fonts;
};
"""

DRIVER = r"""int main(int, char** argv) {
  FontDataServiceImpl service;
  if (std::string(argv[1]) == "GetAllFamilyNames") {
    service.GetAllFamilyNames([](const std::vector<std::string>& names) { std::printf("%zu names\n", names.size()); });
  } else {
    service.MatchFamilyNameCharacter("serif", std::make_unique<mojom::TypefaceStyle>(), {"ja"}, 0x6f22,
                                     [](mojom::MatchFamilyNameResultPtr result) {
                                       std::printf("%s\n", result ? "a typeface" : "no typeface");
                                     });
  }
  return 0;
}
"""


def linux_sections():
    for line in SERIES.read_text().splitlines():
        fields = line.split('#', 1)[0].split()
        if len(fields) < 2 or fields[0] != 'chromium' or (len(fields) == 3 and 'linux' not in fields[2].split(',')):
            continue
        text = (SERIES.parent / fields[1]).read_text()
        start = text.find(f'--- a/{SERVICE}\n')
        if start >= 0:
            end = text.find('\n--- a/', start)
            yield text[start:] if end < 0 else text[start:end + 1]


def original(hunk):
    return ''.join(line[1:] for line in hunk.splitlines(True)[1:] if line.startswith((' ', '-')))


def build(folder):
    source = folder / SERVICE
    source.parent.mkdir(parents=True)
    source.write_text(PINNED_HANDLERS)
    for section in linux_sections():
        header, *hunks = re.split(r'(?m)^(?=@@ )', section)
        copied = [hunk for hunk in hunks if original(hunk) in source.read_text()]
        if copied:
            subprocess.run(['patch', '-p1', '--fuzz=0', '-s'], cwd=folder, check=True, text=True,
                           input=header + ''.join(copied))
    (folder / 'driver.cc').write_text(STAND_INS + source.read_text().split(NEXT_HANDLER)[0] + DRIVER)
    subprocess.run([COMPILER, '-std=c++20', '-w', '-o', str(folder / 'driver'), str(folder / 'driver.cc')], check=True)
    return folder / 'driver'


class LinuxFontServiceRequests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        folder = tempfile.TemporaryDirectory()
        cls.addClassCleanup(folder.cleanup)
        cls.service = build(Path(folder.name))

    def answer(self, request):
        ran = subprocess.run([str(self.service), request], capture_output=True, text=True, timeout=30)
        self.assertEqual(ran.returncode, 0, f'{request} ended the browser: {ran.stderr}')
        return ran.stdout.strip()

    def test_a_font_list_request_gets_an_empty_list(self):
        self.assertEqual(self.answer('GetAllFamilyNames'), '0 names')

    def test_a_character_fallback_request_gets_no_typeface(self):
        self.assertEqual(self.answer('MatchFamilyNameCharacter'), 'no typeface')

    def test_the_copied_handlers_are_the_pinned_chromium_ones(self):
        pins = configparser.ConfigParser()
        pins.read(PINS)
        self.assertEqual(pins['chromium']['commit'], COPIED_FROM,
                         f'Chromium moved: copy MatchFamilyNameCharacter and GetAllFamilyNames from its {SERVICE} '
                         'into PINNED_HANDLERS and update COPIED_FROM')


if __name__ == '__main__':
    unittest.main()
