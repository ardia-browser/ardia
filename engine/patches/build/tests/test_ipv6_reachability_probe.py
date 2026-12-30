from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import unittest

REPO = Path(__file__).resolve().parents[4]
NAME = 'chromium-ipv6-reachability.patch'
RESOLVER = 'net/dns/host_resolver_manager.cc'

HELIUM_NAMESPACE = r"""
const size_t kMaxHostLength = 4096;

bool ResemblesMulticastDNSName(std::string_view hostname) {
  return hostname.ends_with(".local") || hostname.ends_with(".local.");
}

bool ConfigureAsyncDnsNoFallbackFieldTrial() {
  const bool kDefault = false;

  std::string group_name = base::FieldTrialList::FindFullName("AsyncDns");
  if (!group_name.empty()) {
    return base::StartsWith(group_name, "AsyncDnsNoFallback",
                            base::CompareCase::INSENSITIVE_ASCII);
  }
  return kDefault;
}

"""

HELIUM_RESOLVER = r"""
void HostResolverManager::FinishIPv6ReachabilityCheck(
    CompletionOnceCallback callback,
    int rv) {
  SetLastIPv6ProbeResult(rv == OK);
  std::move(callback).Run(OK);
  if (!ipv6_request_callbacks_.empty()) {
    std::vector<CompletionOnceCallback> tmp_request_callbacks;
    ipv6_request_callbacks_.swap(tmp_request_callbacks);
    for (auto& request_callback : tmp_request_callbacks) {
      std::move(request_callback).Run(OK);
    }
  }
}

int HostResolverManager::StartIPv6ReachabilityCheck(
    handles::NetworkHandle target_network,
    const NetLogWithSource& net_log,
    ClientSocketFactory* client_socket_factory,
    CompletionOnceCallback callback) {
  CHECK(target_network_ == handles::kInvalidNetworkHandle ||
        target_network == handles::kInvalidNetworkHandle);

  if (target_network != handles::kInvalidNetworkHandle) {
    return OK;
  }

  if (!check_ipv6_on_wifi_ &&
      RequestWillUseWiFi(target_network_)) {
    probing_ipv6_ = false;
    last_ipv6_probe_result_ = false;
    last_ipv6_probe_time_ = base::TimeTicks();
    return OK;
  }

  probing_ipv6_ = false;
  last_ipv6_probe_result_ = !base::FeatureList::IsEnabled(features::kSetIpv6ProbeFalse);
  last_ipv6_probe_time_ = base::TimeTicks();
  return OK;
}

void HostResolverManager::SetLastIPv6ProbeResult(bool last_ipv6_probe_result) {
  probing_ipv6_ = false;
  last_ipv6_probe_result_ = last_ipv6_probe_result;
  last_ipv6_probe_time_ = tick_clock_->NowTicks();
}

int HostResolverManager::StartGloballyReachableCheck(
    const IPAddress& dest,
    handles::NetworkHandle target_network,
    const NetLogWithSource& net_log,
    ClientSocketFactory* client_socket_factory,
    CompletionOnceCallback callback) {
  std::unique_ptr<DatagramClientSocket> probing_socket =
      client_socket_factory->CreateDatagramClientSocket(
          DatagramSocket::DEFAULT_BIND, target_network, net_log.net_log(),
          net_log.source());
  DatagramClientSocket* probing_socket_ptr = probing_socket.get();
  auto refcounted_socket = base::MakeRefCounted<
      base::RefCountedData<std::unique_ptr<DatagramClientSocket>>>(
      std::move(probing_socket));
  int rv = probing_socket_ptr->ConnectAsync(
      IPEndPoint(dest, GetPortForGloballyReachableCheck()),
      base::BindOnce(&HostResolverManager::RunFinishGloballyReachableCheck,
                     weak_ptr_factory_.GetWeakPtr(), refcounted_socket,
                     std::move(callback)));
  if (rv != ERR_IO_PENDING) {
    rv = FinishGloballyReachableCheck(probing_socket_ptr, rv) ? OK : ERR_FAILED;
  }
  return rv;
}

bool HostResolverManager::FinishGloballyReachableCheck(
    DatagramClientSocket* socket,
    int rv) {
  if (rv != OK) {
    return false;
  }
  IPEndPoint endpoint;
  rv = socket->GetLocalAddress(&endpoint);

  if (rv != OK) {
    return false;
  }
  const IPAddress& address = endpoint.address();

  if (address.IsLinkLocal()) {
    return false;
  }

  if (address.IsIPv6()) {
    const uint8_t kTeredoPrefix[] = {0x20, 0x01, 0, 0};
    if (IPAddressStartsWith(address, kTeredoPrefix)) {
      return false;
    }
  }

  return true;
}

void HostResolverManager::RunFinishGloballyReachableCheck(
    scoped_refptr<base::RefCountedData<std::unique_ptr<DatagramClientSocket>>>
        socket,
    CompletionOnceCallback callback,
    int rv) {
  bool is_reachable = FinishGloballyReachableCheck(socket->data.get(), rv);
  std::move(callback).Run(is_reachable ? OK : ERR_FAILED);
}
"""

PROGRAM = r"""
#include <algorithm>
#include <array>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <functional>
#include <memory>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

#define CHECK(holds) if (!(holds)) std::abort()

const int OK = 0;
const int ERR_IO_PENDING = -1;
const int ERR_FAILED = -2;

struct CompletionOnceCallback {
  std::function<void(int)> run;
  CompletionOnceCallback() = default;
  template <class F> CompletionOnceCallback(F f) : run(std::move(f)) {}
  void Run(int rv) && { run(rv); }
};

namespace base {
struct TimeDelta { int64_t ms; int64_t InMilliseconds() const { return ms; } };
struct TimeTicks {
  int64_t ms = 0;
  bool is_null() const { return ms == 0; }
  TimeDelta operator-(TimeTicks other) const { return {ms - other.ms}; }
};
struct Feature { bool enabled = false; };
struct FeatureList { static bool IsEnabled(const Feature& feature) { return feature.enabled; } };
struct FieldTrialList { static std::string FindFullName(const char*) { return {}; } };
enum class CompareCase { INSENSITIVE_ASCII };
bool StartsWith(std::string_view text, std::string_view prefix, CompareCase) { return text.starts_with(prefix); }
struct DictValue { void Set(const char*, bool) {} };
template <class T> struct RefCountedData {
  T data;
  explicit RefCountedData(T value) : data(std::move(value)) {}
};
template <class T, class U> std::shared_ptr<T> MakeRefCounted(U value) { return std::make_shared<T>(std::move(value)); }
template <class M, class T, class... B> auto BindOnce(M method, T* self, B... bound) {
  return [=](auto... rest) mutable { (self->*method)(std::move(bound)..., rest...); };
}
}
template <class T> using scoped_refptr = std::shared_ptr<T>;
namespace features { base::Feature kSetIpv6ProbeFalse; }
namespace handles {
using NetworkHandle = int64_t;
const NetworkHandle kInvalidNetworkHandle = -1;
}

struct IPAddress {
  std::array<uint8_t, 16> bytes{};
  IPAddress() = default;
  IPAddress(std::array<uint8_t, 16> value) : bytes(value) {}
  explicit IPAddress(const uint8_t (&value)[16]) { std::copy(value, value + 16, bytes.begin()); }
  bool IsIPv6() const { return true; }
  bool IsLinkLocal() const { return bytes[0] == 0xfe && (bytes[1] & 0xc0) == 0x80; }
};
template <size_t N> bool IPAddressStartsWith(const IPAddress& address, const uint8_t (&prefix)[N]) {
  return std::equal(prefix, prefix + N, address.bytes.begin());
}
struct IPEndPoint {
  IPAddress ip;
  IPEndPoint() = default;
  IPEndPoint(const IPAddress& address, int) : ip(address) {}
  const IPAddress& address() const { return ip; }
};

struct Network {
  IPAddress source;
  bool routed = true;
  bool slow = false;
  int sockets = 0;
  std::vector<std::function<void(int)>> connecting;
} network;

struct DatagramSocket { enum BindType { DEFAULT_BIND }; };
struct DatagramClientSocket {
  int ConnectAsync(const IPEndPoint&, CompletionOnceCallback callback) {
    if (network.slow) {
      network.connecting.push_back(callback.run);
      return ERR_IO_PENDING;
    }
    return network.routed ? OK : ERR_FAILED;
  }
  int GetLocalAddress(IPEndPoint* out) const {
    out->ip = network.source;
    return OK;
  }
};
struct ClientSocketFactory {
  template <class... A> std::unique_ptr<DatagramClientSocket> CreateDatagramClientSocket(A&&...) {
    ++network.sockets;
    return std::make_unique<DatagramClientSocket>();
  }
};
enum class NetLogEventType { HOST_RESOLVER_MANAGER_IPV6_REACHABILITY_CHECK };
struct NetLogWithSource {
  template <class P> void AddEvent(NetLogEventType, P params) const { params(); }
  int net_log() const { return 0; }
  int source() const { return 0; }
};
struct TickClock {
  base::TimeTicks now{5000};
  base::TimeTicks NowTicks() const { return now; }
} clock_now;

struct HostResolverManager {
  handles::NetworkHandle target_network_ = handles::kInvalidNetworkHandle;
  bool check_ipv6_on_wifi_ = true;
  bool probing_ipv6_ = false;
  bool last_ipv6_probe_result_ = true;
  base::TimeTicks last_ipv6_probe_time_;
  std::vector<CompletionOnceCallback> ipv6_request_callbacks_;
  TickClock* tick_clock_ = &clock_now;
  struct WeakPtrFactory {
    HostResolverManager* self;
    HostResolverManager* GetWeakPtr() { return self; }
  } weak_ptr_factory_{this};
  bool RequestWillUseWiFi(handles::NetworkHandle) const { return false; }
  int GetPortForGloballyReachableCheck() const { return 443; }
  void FinishIPv6ReachabilityCheck(CompletionOnceCallback, int);
  int StartIPv6ReachabilityCheck(handles::NetworkHandle, const NetLogWithSource&, ClientSocketFactory*, CompletionOnceCallback);
  void SetLastIPv6ProbeResult(bool);
  int StartGloballyReachableCheck(const IPAddress&, handles::NetworkHandle, const NetLogWithSource&, ClientSocketFactory*, CompletionOnceCallback);
  bool FinishGloballyReachableCheck(DatagramClientSocket*, int);
  void RunFinishGloballyReachableCheck(scoped_refptr<base::RefCountedData<std::unique_ptr<DatagramClientSocket>>>, CompletionOnceCallback, int);
};

@NAMESPACE@
@RESOLVER@

void expect(bool holds, const char* failure) {
  if (!holds) {
    std::fprintf(stderr, "%s\n", failure);
    std::exit(1);
  }
}

int main() {
  const IPAddress link_local({0xfe, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1});
  const IPAddress global({0x26, 0x01, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1});
  HostResolverManager manager;
  ClientSocketFactory factory;
  int answered = 0;
  const auto check = [&] {
    return manager.StartIPv6ReachabilityCheck(handles::kInvalidNetworkHandle, NetLogWithSource(), &factory,
                                              CompletionOnceCallback([&](int) { ++answered; }));
  };
  const auto later = [&] { clock_now.now.ms += 1001; };

  network.source = link_local;
  expect(check() == OK && !manager.last_ipv6_probe_result_,
         "a link-local IPv6 source was reported reachable, so AAAA is asked for and IPv6 is dialled");

  later();
  network.source = global;
  expect(check() == OK && manager.last_ipv6_probe_result_, "a global IPv6 source was reported unreachable");
  const int probes = network.sockets;
  expect(check() == OK && network.sockets == probes, "a result under a second old was probed again");

  later();
  network.routed = false;
  expect(check() == OK && !manager.last_ipv6_probe_result_, "no IPv6 route was reported reachable");

  later();
  network.routed = true;
  network.slow = true;
  network.source = link_local;
  manager.last_ipv6_probe_result_ = true;
  expect(check() == ERR_IO_PENDING && check() == ERR_IO_PENDING && network.connecting.size() == 1,
         "requests did not wait on one probe");
  network.connecting[0](OK);
  expect(answered == 2 && !manager.last_ipv6_probe_result_, "waiting requests did not get the probe's answer");

  later();
  network.slow = false;
  network.source = global;
  features::kSetIpv6ProbeFalse.enabled = true;
  const int before = network.sockets;
  expect(check() == OK && !manager.last_ipv6_probe_result_ && network.sockets == before,
         "set-ipv6-probe-false did not turn IPv6 off");
}
"""


def code(lines):
    return [line for line in lines if not line.lstrip().startswith('//')]


def as_the_series_leaves(source):
    if f'chromium {NAME}' not in (REPO / 'engine/patches/series').read_text().splitlines():
        return source
    patch = (REPO / 'engine/patches' / NAME).read_text()
    section = patch.split(f'+++ b/{RESOLVER}\n')[1].split('\n--- a/')[0]
    lines = source.split('\n')
    for hunk in re.split(r'(?m)^@@.*\n', section)[1:]:
        body = hunk.rstrip('\n').split('\n')
        old = code([line[1:] for line in body if not line.startswith('+')])
        new = code([line[1:] for line in body if not line.startswith('-')])
        found = [at for at in range(len(lines)) if lines[at:at + len(old)] == old]
        assert len(found) == 1, f'{NAME} no longer fits the code Helium leaves: {old}'
        lines[found[0]:found[0] + len(old)] = new
    return '\n'.join(lines)


class Ipv6ReachabilityProbeTests(unittest.TestCase):
    def test_ipv6_counts_as_reachable_only_from_a_usable_source_address(self):
        compiler = shutil.which('c++') or shutil.which('clang++')
        self.assertIsNotNone(compiler, 'needs a C++ compiler')
        namespace, resolver = as_the_series_leaves(f'{HELIUM_NAMESPACE}@\n{HELIUM_RESOLVER}').split('@\n')
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'probe.cc'
            path.write_text(PROGRAM.replace('@NAMESPACE@', namespace).replace('@RESOLVER@', resolver))
            binary = Path(directory) / 'probe'
            subprocess.run([compiler, '-std=c++20', path, '-o', binary], check=True)
            ran = subprocess.run([binary], capture_output=True, text=True)
        self.assertEqual(ran.returncode, 0, ran.stderr)


if __name__ == '__main__':
    unittest.main()
