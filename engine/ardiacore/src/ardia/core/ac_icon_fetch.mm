#import "ardia/core/public/ArdiaCore.h"

#include <algorithm>
#include <cstdint>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <utility>

#include "base/functional/bind.h"
#include "base/scoped_observation.h"
#include "base/strings/sys_string_conversions.h"
#include "base/time/time.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/profiles/profile_observer.h"
#include "content/public/browser/storage_partition.h"
#include "net/base/mime_sniffer.h"
#include "net/base/net_errors.h"
#include "net/http/http_response_headers.h"
#include "net/traffic_annotation/network_traffic_annotation.h"
#include "ardia/core/ardiacore_internal.h"
#include "services/network/public/cpp/resource_request.h"
#include "services/network/public/cpp/shared_url_loader_factory.h"
#include "services/network/public/cpp/simple_url_loader.h"
#include "services/network/public/mojom/url_response_head.mojom.h"
#include "third_party/blink/public/common/mime_util/mime_util.h"
#include "url/gurl.h"

namespace {

constexpr base::TimeDelta kTimeout = base::Seconds(30);

constexpr net::NetworkTrafficAnnotationTag kTrafficAnnotation =
    net::DefineNetworkTrafficAnnotation("ardia_icon_fetch", R"(
      semantics {
        sender: "Ardia favicons"
        description:
          "Downloads the favicon of a page the browser shows without a live "
          "tab (a restored or unloaded tab, a bookmark, a history entry)."
        trigger: "The sidebar, bookmarks or history list a page with no icon."
        data: "None: no cookies or credentials are sent."
        destination: WEBSITE
      }
      policy {
        cookies_allowed: NO
        setting: "None."
        policy_exception_justification: "Not implemented."
      })");

bool IsAvif(std::string_view body) {
  if (body.size() < 16 || body.substr(4, 4) != "ftyp") {
    return false;
  }
  const size_t box = std::min<size_t>(
      body.size(), (size_t{static_cast<uint8_t>(body[0])} << 24) |
                       (size_t{static_cast<uint8_t>(body[1])} << 16) |
                       (size_t{static_cast<uint8_t>(body[2])} << 8) |
                       size_t{static_cast<uint8_t>(body[3])});
  for (size_t at = 8; at + 4 <= box; at += at == 8 ? 8 : 4) {
    const std::string_view brand = body.substr(at, 4);
    if (brand == "avif" || brand == "avis") {
      return true;
    }
  }
  return false;
}

bool IsSvgSpace(char c) {
  return c == ' ' || c == '\t' || c == '\r' || c == '\n' || c == '\f';
}

bool IsSvgNameStart(char c) {
  const unsigned char u = static_cast<unsigned char>(c);
  return (u >= 'A' && u <= 'Z') || (u >= 'a' && u <= 'z') || u == '_' ||
         u >= 0x80;
}

bool IsSvgNameChar(char c) {
  const unsigned char u = static_cast<unsigned char>(c);
  return IsSvgNameStart(c) || (u >= '0' && u <= '9') || u == '-' || u == '.';
}

char AsciiLower(char c) {
  return (c >= 'A' && c <= 'Z') ? static_cast<char>(c - 'A' + 'a') : c;
}

bool StartsWithAsciiIgnoreCase(std::string_view text, std::string_view prefix) {
  if (text.size() < prefix.size()) {
    return false;
  }
  for (size_t i = 0; i < prefix.size(); ++i) {
    if (AsciiLower(text[i]) != AsciiLower(prefix[i])) {
      return false;
    }
  }
  return true;
}

bool SkipSvgDoctype(std::string_view body, size_t* pos) {
  size_t i = *pos + 9;
  char quote = '\0';
  int brackets = 0;
  for (; i < body.size(); ++i) {
    const char c = body[i];
    if (quote != '\0') {
      if (c == quote) {
        quote = '\0';
      }
      continue;
    }
    if (brackets > 0) {
      const std::string_view sub = body.substr(i);
      if (sub.starts_with("<!--")) {
        const size_t end = body.find("-->", i + 4);
        if (end == std::string_view::npos) {
          return false;
        }
        i = end + 2;
        continue;
      }
      if (sub.starts_with("<?")) {
        const size_t end = body.find("?>", i + 2);
        if (end == std::string_view::npos) {
          return false;
        }
        i = end + 1;
        continue;
      }
    }
    if (c == '\'' || c == '"') {
      quote = c;
    } else if (c == '[') {
      ++brackets;
    } else if (c == ']' && brackets > 0) {
      --brackets;
    } else if (c == '>' && brackets == 0) {
      *pos = i + 1;
      return true;
    }
  }
  return false;
}

bool HasClosedSvgStartTag(std::string_view rest, size_t after_name) {
  if (after_name >= rest.size()) {
    return false;
  }
  const char boundary = rest[after_name];
  if (boundary == '>') {
    return true;
  }
  if (boundary == '/') {
    return after_name + 1 < rest.size() && rest[after_name + 1] == '>';
  }
  if (!IsSvgSpace(boundary)) {
    return false;
  }
  char quote = '\0';
  for (size_t i = after_name + 1; i < rest.size(); ++i) {
    const char c = rest[i];
    if (quote != '\0') {
      if (c == quote) {
        quote = '\0';
      }
      continue;
    }
    if (c == '\'' || c == '"') {
      quote = c;
    } else if (c == '>') {
      return true;
    } else if (c == '<') {
      return false;
    }
  }
  return false;
}

bool IsSvg(std::string_view body) {
  size_t pos = 0;
  if (body.size() >= 3 && body.starts_with("\xEF\xBB\xBF")) {
    pos = 3;
  }
  while (pos < body.size()) {
    while (pos < body.size() && IsSvgSpace(body[pos])) {
      ++pos;
    }
    const std::string_view rest = body.substr(pos);
    if (rest.starts_with("<!--")) {
      const size_t end = body.find("-->", pos + 4);
      if (end == std::string_view::npos) {
        return false;
      }
      pos = end + 3;
      continue;
    }
    if (rest.starts_with("<?")) {
      const size_t end = body.find("?>", pos + 2);
      if (end == std::string_view::npos) {
        return false;
      }
      pos = end + 2;
      continue;
    }
    if (StartsWithAsciiIgnoreCase(rest, "<!doctype") && rest.size() > 9 &&
        (IsSvgSpace(rest[9]) || rest[9] == '[' || rest[9] == '>')) {
      if (!SkipSvgDoctype(body, &pos)) {
        return false;
      }
      continue;
    }
    break;
  }
  const std::string_view rest = body.substr(pos);
  if (rest.size() < 5 || rest[0] != '<') {
    return false;
  }
  size_t local_start = 1;
  if (!StartsWithAsciiIgnoreCase(rest.substr(1), "svg") ||
      (rest.size() > 4 && rest[4] == ':')) {
    if (!IsSvgNameStart(rest[1])) {
      return false;
    }
    size_t colon = 2;
    while (colon < rest.size() && IsSvgNameChar(rest[colon])) {
      ++colon;
    }
    if (colon >= rest.size() || rest[colon] != ':') {
      return false;
    }
    local_start = colon + 1;
  }
  if (!StartsWithAsciiIgnoreCase(rest.substr(local_start), "svg")) {
    return false;
  }
  return HasClosedSvgStartTag(rest, local_start + 3);
}

bool IsIconBody(std::string_view body, const std::string& mime_type) {
  if (body.empty()) {
    return false;
  }
  if (mime_type == "image/svg+xml" && IsSvg(body)) {
    return true;
  }
  if (IsAvif(body)) {
    return blink::IsSupportedImageMimeType("image/avif");
  }
  if (body.starts_with(std::string_view("\x00\x00\x02\x00", 4))) {
    return true;
  }
  std::string sniffed;
  return net::SniffMimeTypeFromLocalData(body, &sniffed) &&
         (sniffed == "image/png" || sniffed == "image/jpeg" ||
          sniffed == "image/gif" || sniffed == "image/webp" ||
          sniffed == "image/x-icon" || sniffed == "image/bmp");
}

class IconFetch : public ProfileObserver {
 public:
  static void Start(Profile* profile,
                    const GURL& url,
                    size_t max_bytes,
                    void (^completion)(NSData* _Nullable)) {
    (new IconFetch(profile, completion))->Load(profile, url, max_bytes);
  }

  IconFetch(const IconFetch&) = delete;
  IconFetch& operator=(const IconFetch&) = delete;

 private:
  IconFetch(Profile* profile, void (^completion)(NSData* _Nullable))
      : completion_(completion) {
    observation_.Observe(profile);
  }
  ~IconFetch() override = default;

  void Load(Profile* profile, const GURL& url, size_t max_bytes) {
    auto request = std::make_unique<network::ResourceRequest>();
    request->url = url;
    request->method = "GET";
    request->credentials_mode = network::mojom::CredentialsMode::kOmit;
    request->destination = network::mojom::RequestDestination::kImage;
    loader_ = network::SimpleURLLoader::Create(std::move(request),
                                               kTrafficAnnotation);
    loader_->SetTimeoutDuration(kTimeout);
    loader_->DownloadToString(
        profile->GetDefaultStoragePartition()
            ->GetURLLoaderFactoryForBrowserProcess()
            .get(),
        base::BindOnce(&IconFetch::OnLoaded, base::Unretained(this)),
        max_bytes);
  }

  void OnLoaded(std::optional<std::string> body) {
    const network::mojom::URLResponseHead* head = loader_->ResponseInfo();
    const bool ok = loader_->NetError() == net::OK && body && head &&
                    head->headers && head->headers->response_code() == 200 &&
                    IsIconBody(*body, head->mime_type);
    Finish(ok ? [NSData dataWithBytes:body->data() length:body->size()] : nil);
  }

  void OnProfileWillBeDestroyed(Profile* profile) override { Finish(nil); }

  void Finish(NSData* _Nullable data) {
    void (^completion)(NSData* _Nullable) = completion_;
    delete this;
    dispatch_async(dispatch_get_main_queue(), ^{
      completion(data);
    });
  }

  void (^completion_)(NSData* _Nullable);
  std::unique_ptr<network::SimpleURLLoader> loader_;
  base::ScopedObservation<Profile, ProfileObserver> observation_{this};
};

}

@implementation ArdiaCoreProfile (Icons)

- (void)fetchIcon:(NSString*)url
         maxBytes:(NSUInteger)maxBytes
       completion:(void (^)(NSData* _Nullable body))completion {
  const GURL target(base::SysNSStringToUTF8(url ?: @""));
  Profile* profile = self.chromeProfile;
  if (!profile || ardiacore::IsProfileDying(profile) ||
      !target.SchemeIsHTTPOrHTTPS() || maxBytes == 0) {
    dispatch_async(dispatch_get_main_queue(), ^{
      completion(nil);
    });
    return;
  }
  IconFetch::Start(
      profile, target,
      std::min<size_t>(maxBytes,
                       network::SimpleURLLoader::kMaxBoundedStringDownloadSize),
      completion);
}

@end
