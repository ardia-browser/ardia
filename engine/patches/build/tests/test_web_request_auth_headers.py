from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

REPO = Path(__file__).resolve().parents[4]
NAME = 'chromium-web-request-auth-headers.patch'
HELPERS_PATH = 'extensions/browser/api/web_request/web_request_api_helpers.cc'
PATCH = REPO / 'engine/patches' / NAME
SERIES = REPO / 'engine/patches/series'
WINDOWS_ACCEPTED = REPO / 'engine/windows/accepted-patches.txt'
COMPILER = shutil.which('clang++') or shutil.which('g++')

HARNESS_HEAD = r'''
#include <cassert>
#include <cstring>
#include <map>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

#define DCHECK(cond) assert(cond)

namespace base {
template <typename T>
std::shared_ptr<T> MakeRefCounted(std::string raw) {
  return std::make_shared<T>(std::move(raw));
}
}

template <typename T>
using scoped_refptr = std::shared_ptr<T>;

struct GURL {
  std::string value;
  bool is_valid() const { return !value.empty(); }
};

namespace net {
struct HttpResponseHeaders {
  std::string raw;
  explicit HttpResponseHeaders(std::string raw_value = "") : raw(std::move(raw_value)) {}
  const std::string& raw_headers() const { return raw; }
  bool HasHeader(const std::string& name) const {
    return raw.find(name) != std::string::npos;
  }
  bool EnumerateHeaderLines(size_t* iter, std::string* name, std::string* value) const {
    if (*iter != 0 || raw.empty()) {
      return false;
    }
    *iter = 1;
    *name = "x-orig";
    *value = raw;
    return true;
  }
};
}

using ResponseHeader = std::pair<std::string, std::string>;
using ResponseHeaders = std::vector<ResponseHeader>;

struct EventResponseDelta {
  bool cancel = false;
  GURL new_url;
  ResponseHeaders added_response_headers;
  ResponseHeaders deleted_response_headers;
  std::vector<int> response_cookie_modifications;
};

using EventResponseDeltas = std::vector<EventResponseDelta>;

struct DNRRequestAction {
  std::string header;
  std::string value;
};

struct DNRHeaderAction {};

struct WebRequestInfo {
  GURL url;
  std::optional<std::vector<DNRRequestAction>> dnr_actions;
};

bool ModifyResponseHeadersForAction(
    const GURL&,
    const net::HttpResponseHeaders* original_response_headers,
    scoped_refptr<net::HttpResponseHeaders>* override_response_headers,
    const DNRRequestAction& action,
    std::map<std::string_view, std::vector<DNRHeaderAction>>*) {
  if (!override_response_headers->get()) {
    *override_response_headers =
        base::MakeRefCounted<net::HttpResponseHeaders>(
            original_response_headers->raw_headers());
  }
  override_response_headers->get()->raw += ";" + action.header + "=" + action.value;
  return true;
}

EventResponseDelta CalculateOnHeadersReceivedDelta(
    bool cancel,
    const GURL& new_url,
    const net::HttpResponseHeaders* old_response_headers,
    ResponseHeaders* new_response_headers) {
  EventResponseDelta result;
'''

HARNESS_AFTER_DELTA = r'''
  size_t iter = 0;
  std::string name;
  std::string value;
  while (old_response_headers->EnumerateHeaderLines(&iter, &name, &value)) {
    result.deleted_response_headers.emplace_back(name, value);
  }
  for (const auto& header : *new_response_headers) {
    result.added_response_headers.push_back(header);
  }
  return result;
}

void MergeCookiesInOnHeadersReceivedResponses(
    const EventResponseDeltas& deltas,
    const net::HttpResponseHeaders* original_response_headers,
    scoped_refptr<net::HttpResponseHeaders>* override_response_headers) {
  bool cookie_modifications_exist = false;
  for (const auto& delta : deltas) {
    cookie_modifications_exist |= !delta.response_cookie_modifications.empty();
  }
  if (!cookie_modifications_exist) {
    return;
  }
'''

HARNESS_AFTER_COOKIES = r'''
  override_response_headers->get()->raw += ";Set-Cookie:a=b";
}

void MergeOnHeadersReceivedResponses(
    const WebRequestInfo& request,
    const EventResponseDeltas& deltas,
    const net::HttpResponseHeaders* original_response_headers,
    scoped_refptr<net::HttpResponseHeaders>* override_response_headers,
    bool* response_headers_modified,
    std::vector<const DNRRequestAction*>* matched_dnr_actions) {
  DCHECK(response_headers_modified);
  *response_headers_modified = false;
'''

HARNESS_AFTER_MERGE = r'''
    bool headers_modified_for_action = ModifyResponseHeadersForAction(
        request.url, original_response_headers, override_response_headers,
        action, &dnr_header_actions);
    *response_headers_modified |= headers_modified_for_action;
    if (headers_modified_for_action) {
      matched_dnr_actions->push_back(&action);
    }
  }
  for (const auto& delta : deltas) {
    if (delta.added_response_headers.empty()) {
      continue;
    }
    if (override_response_headers->get() == nullptr) {
      *override_response_headers =
          base::MakeRefCounted<net::HttpResponseHeaders>(
              original_response_headers->raw_headers());
    }
    *response_headers_modified = true;
  }
}

int main(int argc, char** argv) {
  assert(argc == 2);
  const std::string scenario = argv[1];
  ResponseHeaders replacements = {{"x-test", "value"}};
  if (scenario == "delta-null") {
    auto delta = CalculateOnHeadersReceivedDelta(false, GURL(), nullptr, &replacements);
    assert(!delta.cancel);
    assert(delta.added_response_headers.empty());
    assert(delta.deleted_response_headers.empty());
    return 0;
  }
  if (scenario == "delta-null-cancel") {
    auto delta = CalculateOnHeadersReceivedDelta(true, GURL(), nullptr, &replacements);
    assert(delta.cancel);
    assert(delta.added_response_headers.empty());
    assert(delta.deleted_response_headers.empty());
    return 0;
  }
  if (scenario == "delta-nonnull") {
    auto orig = base::MakeRefCounted<net::HttpResponseHeaders>("200");
    auto delta = CalculateOnHeadersReceivedDelta(false, GURL(), orig.get(), &replacements);
    assert(delta.added_response_headers.size() == 1);
    assert(delta.deleted_response_headers.size() == 1);
    return 0;
  }
  if (scenario == "cookies-null") {
    EventResponseDelta delta;
    delta.response_cookie_modifications.push_back(1);
    EventResponseDeltas deltas = {delta};
    scoped_refptr<net::HttpResponseHeaders> override_headers;
    MergeCookiesInOnHeadersReceivedResponses(deltas, nullptr, &override_headers);
    assert(!override_headers);
    return 0;
  }
  if (scenario == "cookies-nonnull") {
    EventResponseDelta delta;
    delta.response_cookie_modifications.push_back(1);
    EventResponseDeltas deltas = {delta};
    auto orig = base::MakeRefCounted<net::HttpResponseHeaders>("200");
    scoped_refptr<net::HttpResponseHeaders> override_headers;
    MergeCookiesInOnHeadersReceivedResponses(deltas, orig.get(), &override_headers);
    assert(override_headers);
    assert(override_headers->HasHeader("Set-Cookie:a=b"));
    return 0;
  }
  if (scenario == "merge-dnr-null") {
    WebRequestInfo info;
    info.url = GURL{"http://example.com"};
    info.dnr_actions = std::vector<DNRRequestAction>{{"x-test", "value"}};
    EventResponseDeltas deltas;
    scoped_refptr<net::HttpResponseHeaders> override_headers;
    bool modified = true;
    std::vector<const DNRRequestAction*> matched;
    MergeOnHeadersReceivedResponses(info, deltas, nullptr, &override_headers, &modified, &matched);
    assert(!override_headers);
    assert(!modified);
    assert(matched.empty());
    return 0;
  }
  if (scenario == "merge-delta-null") {
    WebRequestInfo info;
    info.url = GURL{"http://example.com"};
    info.dnr_actions = std::vector<DNRRequestAction>{};
    EventResponseDelta delta;
    delta.added_response_headers.emplace_back("x-test", "value");
    EventResponseDeltas deltas = {delta};
    scoped_refptr<net::HttpResponseHeaders> override_headers;
    bool modified = true;
    std::vector<const DNRRequestAction*> matched;
    MergeOnHeadersReceivedResponses(info, deltas, nullptr, &override_headers, &modified, &matched);
    assert(!override_headers);
    assert(!modified);
    assert(matched.empty());
    return 0;
  }
  if (scenario == "merge-401-407") {
    for (const char* status : {"401", "407"}) {
      WebRequestInfo info;
      info.url = GURL{"http://example.com"};
      info.dnr_actions = std::vector<DNRRequestAction>{{"x-test", "value"}};
      EventResponseDeltas deltas;
      auto orig = base::MakeRefCounted<net::HttpResponseHeaders>(status);
      scoped_refptr<net::HttpResponseHeaders> override_headers;
      bool modified = false;
      std::vector<const DNRRequestAction*> matched;
      MergeOnHeadersReceivedResponses(info, deltas, orig.get(), &override_headers, &modified, &matched);
      assert(override_headers);
      assert(modified);
      assert(matched.size() == 1);
      assert(override_headers->HasHeader(status));
      assert(override_headers->HasHeader("x-test=value"));
    }
    return 0;
  }
  return 2;
}
'''


def helper_hunks():
    hunks = []
    in_helpers = False
    current = None
    for line in PATCH.read_text(encoding='utf-8').splitlines():
        if line.startswith('+++ b/'):
            in_helpers = line[6:] == HELPERS_PATH
            current = None
        elif in_helpers and line.startswith('@@ '):
            current = []
            hunks.append(current)
        elif in_helpers and current is not None:
            current.append(line)
    return hunks


def side_lines(hunk, sign):
    return '\n'.join(
        line[1:] for line in hunk if line.startswith((' ', sign))
    )


def build_source(sign):
    hunks = helper_hunks()
    assert len(hunks) == 3, f'expected 3 helper hunks, got {len(hunks)}'
    delta = side_lines(hunks[0], sign)
    cookies = side_lines(hunks[1], sign)
    merge_lines = side_lines(hunks[2], sign).splitlines()
    cut = next(
        index for index, line in enumerate(merge_lines)
        if 'ModifyResponseHeadersForAction(' in line
    )
    merge = '\n'.join(merge_lines[:cut])
    return (
        HARNESS_HEAD
        + delta
        + HARNESS_AFTER_DELTA
        + cookies
        + HARNESS_AFTER_COOKIES
        + merge
        + HARNESS_AFTER_MERGE
    )


class WebRequestAuthHeadersTests(unittest.TestCase):
    def test_every_platform_applies_the_patch_before_layers(self):
        lines = [raw.split() for raw in SERIES.read_text(encoding='utf-8').splitlines()]
        names = [fields[1] for fields in lines if len(fields) >= 2]
        self.assertIn(['chromium', NAME], lines)
        self.assertLess(names.index(NAME), names.index('engine/chromium'))
        self.assertIn(NAME, WINDOWS_ACCEPTED.read_text(encoding='utf-8').splitlines())

    @unittest.skipUnless(COMPILER, 'requires a C++ compiler')
    def test_missing_headers_crash_upstream_and_survive_patched(self):
        with tempfile.TemporaryDirectory(prefix='ardia-web-request-auth-') as root:
            binaries = {}
            for mode, sign in (('upstream', '-'), ('patched', '+')):
                source = Path(root, f'{mode}.cc')
                binary = Path(root, mode)
                source.write_text(build_source(sign), encoding='utf-8')
                subprocess.run(
                    [COMPILER, '-std=c++20', '-O0', '-Wall', '-Werror', str(source), '-o', str(binary)],
                    check=True,
                )
                binaries[mode] = binary

            for scenario in ('delta-null', 'delta-null-cancel', 'cookies-null', 'merge-dnr-null', 'merge-delta-null'):
                with self.subTest(mode='upstream', scenario=scenario):
                    upstream = subprocess.run([str(binaries['upstream']), scenario], timeout=10)
                    self.assertNotEqual(upstream.returncode, 0, f'expected upstream crash for {scenario}')
                with self.subTest(mode='patched', scenario=scenario):
                    patched = subprocess.run([str(binaries['patched']), scenario], timeout=10)
                    self.assertEqual(patched.returncode, 0, f'patched failed for {scenario}')

            for scenario in ('delta-nonnull', 'cookies-nonnull', 'merge-401-407'):
                for mode in ('upstream', 'patched'):
                    with self.subTest(mode=mode, scenario=scenario):
                        ran = subprocess.run([str(binaries[mode]), scenario], timeout=10)
                        self.assertEqual(ran.returncode, 0, f'{mode} failed for {scenario}')


if __name__ == '__main__':
    unittest.main()
