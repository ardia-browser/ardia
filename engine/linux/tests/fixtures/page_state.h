#ifndef ARDIA_TEST_PAGE_STATE_H_
#define ARDIA_TEST_PAGE_STATE_H_

#include <algorithm>
#include <array>
#include <cassert>
#include <climits>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <functional>
#include <map>
#include <memory>
#include <optional>
#include <span>
#include <string>
#include <string_view>
#include <type_traits>
#include <utility>
#include <variant>
#include <vector>

#include "base/functional/bind.h"
#include "base/memory/weak_ptr.h"
#include "base/no_destructor.h"
#include "base/strings/string_util.h"
#include "base/values.h"

namespace base {
enum TerminationStatus : int { TERMINATION_STATUS_NORMAL_TERMINATION=0,TERMINATION_STATUS_ABNORMAL_TERMINATION=1,TERMINATION_STATUS_PROCESS_WAS_KILLED=2,TERMINATION_STATUS_PROCESS_CRASHED=3,TERMINATION_STATUS_STILL_RUNNING=4,TERMINATION_STATUS_LAUNCH_FAILED=7,TERMINATION_STATUS_OOM=8,TERMINATION_STATUS_EVICTED_FOR_MEMORY=9 };
class CheckedObserver {};
template<class T> std::string HexEncode(const T& bytes) { std::string result; for (auto c:bytes) result+=StringPrintf("%02X",static_cast<unsigned char>(c)); return result; }
struct Time { double value=0; double InMillisecondsFSinceUnixEpoch() const { return value; } };
}

class GURL {
 public:
  GURL() = default;
  explicit GURL(std::string value):value_(std::move(value)) {
    auto colon=value_.find(':'); if (colon==std::string::npos) return; scheme_=value_.substr(0,colon);
    if (value_.substr(colon,3)=="://") { auto start=colon+3; auto end=value_.find('/',start); host_=value_.substr(start,end-start); std::transform(host_.begin(),host_.end(),host_.begin(),::tolower); }
  }
  bool is_valid() const { return !scheme_.empty() && value_.find(' ')==std::string::npos; }
  const std::string& spec() const { return value_; }
  std::string_view host() const { return host_; }
  bool has_port() const { return host_.find(':')!=std::string::npos; }
  bool SchemeIs(std::string_view scheme) const { return scheme_==scheme; }
  bool SchemeIsHTTPOrHTTPS() const { return SchemeIs("http") || SchemeIs("https"); }
  bool SchemeIsFile() const { return SchemeIs("file"); }
 private: std::string value_,scheme_,host_;
};
namespace blink::mojom { struct FaviconURL { GURL icon_url; }; using FaviconURLPtr=std::shared_ptr<FaviconURL>; }
namespace url { struct Origin { GURL value; static Origin Create(GURL url) { return {url}; } std::string Serialize() const { return std::string(value.SchemeIs("https")?"https://":"http://")+std::string(value.host()); } bool IsSameOriginWith(const Origin& other) const { return Serialize()==other.Serialize(); } }; }
namespace ui { class BaseWindow {}; }
namespace views { class Widget { public: base::WeakPtr<Widget> GetWeakPtr() { return weak_.GetWeakPtr(); } private: base::WeakPtrFactory<Widget> weak_{this}; }; }
class Profile {
 public: base::WeakPtr<Profile> GetWeakPtr() { return weak_.GetWeakPtr(); }
  static Profile* FromBrowserContext(Profile* context) { return context; }
 private: base::WeakPtrFactory<Profile> weak_{this};
};
namespace net {
using CertStatus=uint32_t;
using SHA256HashValue=std::array<unsigned char,32>;
struct CertPrincipal { std::string common_name, country_name; std::vector<std::string> organization_names; std::string GetDisplayName() const { return common_name; } };
struct X509Certificate {
  CertPrincipal subject_,issuer_;
  base::Time start{1700000000123},end{1900000000456};
  std::vector<unsigned char> serial{1,2,255};
  std::vector<int> intermediates{1,2};
  const CertPrincipal& subject() const { return subject_; }
  const CertPrincipal& issuer() const { return issuer_; }
  base::Time valid_start() const { return start; }
  base::Time valid_expiry() const { return end; }
  auto serial_number() const { return std::span<const unsigned char>(serial); }
  const auto& intermediate_buffers() const { return intermediates; }
  const void* cert_buffer() const { return this; }
  static SHA256HashValue CalculateFingerprint256(const void*) { return {}; }
};
constexpr CertStatus CERT_STATUS_COMMON_NAME_INVALID=1,CERT_STATUS_DATE_INVALID=2,CERT_STATUS_AUTHORITY_INVALID=4,CERT_STATUS_REVOKED=32,CERT_STATUS_INVALID=128,CERT_STATUS_WEAK_SIGNATURE_ALGORITHM=256,CERT_STATUS_NON_UNIQUE_NAME=1024,CERT_STATUS_WEAK_KEY=2048,CERT_STATUS_PINNED_KEY_MISSING=8192,CERT_STATUS_NAME_CONSTRAINT_VIOLATION=16384,CERT_STATUS_VALIDITY_TOO_LONG=32768,CERT_STATUS_CERTIFICATE_TRANSPARENCY_REQUIRED=1<<24,CERT_STATUS_IS_EV=1<<16,CERT_STATUS_NO_REVOCATION_MECHANISM=8,CERT_STATUS_UNABLE_TO_CHECK_REVOCATION=16,CERT_STATUS_ALL_ERRORS=0xFF00FFFF;
enum {SSL_CONNECTION_VERSION_TLS1=1,SSL_CONNECTION_VERSION_TLS1_1,SSL_CONNECTION_VERSION_TLS1_2,SSL_CONNECTION_VERSION_TLS1_3,SSL_CONNECTION_VERSION_QUIC};
inline int SSLConnectionStatusToVersion(int value) { return value; }
}
namespace security_state {
struct VisibleSecurityState {
  bool connection_info_initialized=false;
  std::shared_ptr<net::X509Certificate> certificate;
  net::CertStatus cert_status=0;
  int connection_status=0;
  bool ran_mixed_content=false, displayed_mixed_content=false, ran_content_with_cert_errors=false, displayed_content_with_cert_errors=false, contained_mixed_form=false,is_error_page=false;
};
}
namespace content {
class WebContents;
struct RenderFrameHost;
struct RenderProcessHost {
  int id=1; bool alive=true; int shutdown=-1;
  int GetDeprecatedID() const { return id; }
  bool IsInitializedAndNotDead() { return alive; }
  bool Shutdown(int code) { shutdown=code; alive=false; return true; }
};
struct RenderWidgetHost;
inline std::map<std::pair<int,int>,RenderWidgetHost*>& RenderWidgetHosts() { static std::map<std::pair<int,int>,RenderWidgetHost*> hosts; return hosts; }
struct RenderWidgetHost {
  RenderProcessHost* process; int routing; bool unresponsive=false;
  RenderWidgetHost(RenderProcessHost* p,int r):process(p),routing(r) { RenderWidgetHosts()[{p->id,r}]=this; }
  ~RenderWidgetHost() { RenderWidgetHosts().erase({process->id,routing}); }
  RenderProcessHost* GetProcess() const { return process; }
  int GetRoutingID() { return routing; }
  bool IsCurrentlyUnresponsive() { return unresponsive; }
  static RenderWidgetHost* FromID(int process,int routing) { auto it=RenderWidgetHosts().find({process,routing}); return it==RenderWidgetHosts().end()?nullptr:it->second; }
};
enum { RESULT_CODE_HUNG=4 };
struct WeakDocumentPtr {
  base::WeakPtr<RenderFrameHost> value;
  RenderFrameHost* AsRenderFrameHostIfValid() const { return value.get(); }
};
struct Page { bool primary=true; bool IsPrimary() const { return primary; } };
struct RenderFrameHost {
  bool live=true, main=true, active=true;
  GURL url{"https://example.com/page"};
  Page page;
  std::vector<std::pair<std::string,std::string>> calls;
  WeakDocumentPtr GetWeakDocumentPtr() { return {document.GetWeakPtr()}; }
  bool IsRenderFrameLive() const { return live; }
  bool IsActive() const { return active; }
  bool IsInPrimaryMainFrame() const { return main && page.primary; }
  const Page& GetPage() const { return page; }
  const GURL& GetLastCommittedURL() const { return url; }
  url::Origin GetLastCommittedOrigin() const { return url::Origin::Create(url); }
  RenderFrameHost* GetOutermostMainFrame() { return this; }
  Profile* GetBrowserContext() { return nullptr; }
  void NewDocument() { document.InvalidateWeakPtrs(); }
  base::WeakPtrFactory<RenderFrameHost> document{this};
};
struct NavigationEntry { GURL url{"https://example.test/"}; bool initial=false; GURL GetURL() const { return url; } bool IsInitialEntry() const { return initial; } };
struct NavigationController {
  NavigationEntry* entry=nullptr;
  NavigationEntry* pending=nullptr;
  NavigationEntry* GetPendingEntry() { return pending; }
  bool needs_reload=false; int loads=0;
  bool NeedsReload() { return needs_reload; }
  void LoadIfNecessary() { ++loads; needs_reload=false; }
  int current=2, size=4, last=0, checks=0, goes=0;
  NavigationEntry* visible=nullptr;
  NavigationEntry* GetVisibleEntry() { return visible ? visible : entry; }
  NavigationEntry* GetLastCommittedEntry() { return entry; }
  int GetCurrentEntryIndex() { return current; }
  int GetEntryCount() { return size; }
  bool CanGoToOffset(int n) { ++checks; return current+n>=0 && current+n<size; }
  void GoToOffset(int n) { ++goes;last=n;current+=n; }
};
struct NavigationHandle {
  bool primary=true,same=false,committed=false; int64_t id=1;
  bool IsInPrimaryMainFrame() const { return primary; }
  bool IsSameDocument() const { return same; }
  bool HasCommitted() const { return committed; }
  int64_t GetNavigationId() const { return id; }
};
class WebContentsObserver {
 public:
  explicit WebContentsObserver(WebContents* contents=nullptr);
  virtual ~WebContentsObserver();
  void Observe(WebContents* contents);
  WebContents* web_contents() const { return contents_; }
  void ResetWebContents() { Observe(nullptr); }
  virtual void PrimaryPageChanged(Page&) {}
  virtual void DidStartNavigation(NavigationHandle*) {}
  virtual void DidFinishNavigation(NavigationHandle*) {}
  virtual void WebContentsDestroyed() {}
  virtual void DidChangeVisibleSecurityState() {}
  virtual void DidChangeThemeColor() {}
  virtual void OnPageScaleFactorChanged(float) {}
  virtual void DidToggleFullscreenModeForTab(bool,bool) {}
  virtual void PrimaryMainFrameRenderProcessGone(base::TerminationStatus) {}
 private: WebContents* contents_=nullptr;
};
class WebContents {
 public:
  explicit WebContents(Profile* p):profile(p) {}
  ~WebContents() { destroying=true; auto copy=observers; for(auto* o:copy) if (std::find(observers.begin(),observers.end(),o)!=observers.end()) o->WebContentsDestroyed(); copy=observers; for(auto* o:copy) o->ResetWebContents(); }
  base::WeakPtr<WebContents> GetWeakPtr() { return weak.GetWeakPtr(); }
  void InvalidateWeakPtrsForTest() { weak.InvalidateWeakPtrs(); }
  RenderFrameHost* GetPrimaryMainFrame() const { return primary; }
  template<class Fn> void ForEachRenderFrameHost(Fn&& fn) { if (primary) fn(primary); }
  Profile* GetBrowserContext() const { return profile; }
  NavigationController& GetController() { return controller; }
  GURL GetLastCommittedURL() const { return committed; }
  std::optional<uint32_t> GetThemeColor() { return theme; }
  const std::vector<blink::mojom::FaviconURLPtr>& GetFaviconURLs() { return favicons; }
  std::vector<blink::mojom::FaviconURLPtr> favicons;
  template<class F> void Notify(F fn) { auto copy=observers; for(auto* o:copy) if(std::find(observers.begin(),observers.end(),o)!=observers.end()) fn(o); }
  Profile* profile;
  RenderFrameHost frame;
  RenderFrameHost* primary=&frame;
  NavigationEntry entry;
  NavigationController controller{&entry};
  GURL committed{"https://example.test/"};
  std::optional<uint32_t> theme;
  security_state::VisibleSecurityState security;
  void* zoom=nullptr;
  void* popups=nullptr;
  bool fullscreen=false;
  bool destroying=false;
  bool IsBeingDestroyed() { return destroying; }
  std::optional<base::TerminationStatus> crashed;
  int crash_code=0;
  bool IsFullscreen() { return fullscreen; }
  bool IsCrashed() { return crashed.has_value(); }
  base::TerminationStatus GetCrashedStatus() { return crashed.value_or(base::TERMINATION_STATUS_STILL_RUNNING); }
  int GetCrashedErrorCode() { return crash_code; }
  bool discarded=false;
  bool WasDiscarded() { return discarded; }
  enum class Shown { HIDDEN, OCCLUDED, VISIBLE } visibility=Shown::HIDDEN;
  Shown GetVisibility() const { return visibility; }
  std::vector<bool> freezes;
  void SetPageFrozen(bool frozen) { assert(frozen || visibility!=Shown::VISIBLE); freezes.push_back(frozen); }
  GURL GetVisibleURL() const { return entry.url; }
  std::vector<WebContentsObserver*> observers;
 private: base::WeakPtrFactory<WebContents> weak{this};
};
inline WebContentsObserver::WebContentsObserver(WebContents* contents) { Observe(contents); }
inline WebContentsObserver::~WebContentsObserver() { Observe(nullptr); }
inline void WebContentsObserver::Observe(WebContents* contents) { if(contents_) std::erase(contents_->observers,this);contents_=contents; if(contents_) contents_->observers.push_back(this); }
using Visibility=WebContents::Shown;
enum PageZoom { PAGE_ZOOM_OUT=-1,PAGE_ZOOM_RESET=0,PAGE_ZOOM_IN=1 };
}
class TabStripModel {
 public: std::vector<content::WebContents*> tabs;
  int lookups=0;
  int GetIndexOfWebContents(const content::WebContents* contents) { ++lookups; auto it=std::find(tabs.begin(),tabs.end(),contents); return it==tabs.end()?-1:it-tabs.begin(); }
  bool ContainsIndex(int index) const { return index>=0 && index<static_cast<int>(tabs.size()); }
  int count() const { return static_cast<int>(tabs.size()); }
  content::WebContents* GetWebContentsAt(int index) const { return ContainsIndex(index)?tabs[index]:nullptr; }
};
class BrowserWindowInterface {
 public:
  explicit BrowserWindowInterface(Profile* p):profile(p) {}
  base::WeakPtr<BrowserWindowInterface> GetWeakPtr() { return weak.GetWeakPtr(); }
  Profile* GetProfile() { return profile; }
  ui::BaseWindow* GetWindow() { return window; }
  TabStripModel* GetTabStripModel() { return &strip; }
  Profile* profile;
  ui::BaseWindow own_window;
  ui::BaseWindow* window=&own_window;
  TabStripModel strip;
 private: base::WeakPtrFactory<BrowserWindowInterface> weak{this};
};
namespace security_state { inline std::unique_ptr<VisibleSecurityState> GetVisibleSecurityState(content::WebContents* contents) { return std::make_unique<VisibleSecurityState>(contents->security); } }
namespace blink { inline constexpr double kMinimumBrowserZoomFactor=0.25,kMaximumBrowserZoomFactor=5.0; }
namespace blink { inline double ZoomLevelToZoomFactor(double level) { return std::pow(1.2,level); } inline double ZoomFactorToZoomLevel(double factor) { return std::log(factor)/std::log(1.2); } }
namespace zoom {
class ZoomObserver;
class ZoomController {
 public:
  struct ZoomChangedEventData {};
  static ZoomController* FromWebContents(content::WebContents* contents) { return static_cast<ZoomController*>(contents->zoom); }
  void AddObserver(ZoomObserver* observer) { observers.push_back(observer); }
  void RemoveObserver(ZoomObserver* observer) { std::erase(observers,observer); }
  double GetZoomLevel() const { return level; }
  bool IsAtDefaultZoom() const { return level==fallback; }
  bool PageScaleFactorIsOne() const { return scale_one; }
  double level=0,fallback=0;bool scale_one=true;
  std::vector<ZoomObserver*> observers;
  ~ZoomController();
};
class ZoomObserver : public base::CheckedObserver {
 public: virtual void OnZoomControllerDestroyed(ZoomController*)=0; virtual void OnZoomChanged(const ZoomController::ZoomChangedEventData&) {}
};
inline ZoomController::~ZoomController() { auto copy=observers; for(auto* o:copy) o->OnZoomControllerDestroyed(this); assert(observers.empty()); }
struct PageZoom { static void Zoom(content::WebContents* contents,content::PageZoom step) { auto* c=ZoomController::FromWebContents(contents); c->level=step==content::PAGE_ZOOM_RESET?c->fallback:c->level+static_cast<int>(step); auto copy=c->observers;for(auto* o:copy) if(std::find(c->observers.begin(),c->observers.end(),o)!=c->observers.end()) o->OnZoomChanged({}); } };
}
enum class WindowOpenDisposition { kCurrentTab, kNewForegroundTab, kNewBackgroundTab, kNewPopup };
namespace blocked_content {
class UrlListManager {
 public:
  class Observer { public: virtual ~Observer()=default; virtual void BlockedUrlAdded(int32_t id,const GURL& url)=0; };
  void AddObserver(Observer* o) { observers.push_back(o); }
  void RemoveObserver(Observer* o) { std::erase(observers,o); }
  void NotifyObservers(int32_t id,const GURL& url) { auto copy=observers; for(auto* o:copy) if(std::find(observers.begin(),observers.end(),o)!=observers.end()) o->BlockedUrlAdded(id,url); }
  std::vector<Observer*> observers;
};
class PopupBlockerTabHelper {
 public:
  typedef std::map<int32_t,GURL> PopupIdMap;
  static PopupBlockerTabHelper* FromWebContents(content::WebContents* contents) { return static_cast<PopupBlockerTabHelper*>(contents->popups); }
  UrlListManager* manager() { return &manager_; }
  PopupIdMap GetBlockedPopupRequests() { return blocked; }
  void ShowBlockedPopup(int32_t id,WindowOpenDisposition disposition) { if(!blocked.erase(id)) return; shown.push_back({id,disposition}); if(on_show) on_show(); }
  void Block(int32_t id,GURL url) { blocked[id]=url; manager_.NotifyObservers(id,url); }
  PopupIdMap blocked;
  std::vector<std::pair<int32_t,WindowOpenDisposition>> shown;
  std::function<void()> on_show;
 private: UrlListManager manager_;
};
}
enum class ContentSettingsType { POPUPS };
enum ContentSetting { CONTENT_SETTING_ALLOW=1 };
struct HostContentSettingsMap {
  std::vector<std::pair<std::string,ContentSetting>> set;
  void SetContentSettingDefaultScope(const GURL& primary,const GURL&,ContentSettingsType,ContentSetting setting) { set.push_back({primary.spec(),setting}); }
};
struct HostContentSettingsMapFactory {
  static HostContentSettingsMap* GetForProfile(Profile*) { static HostContentSettingsMap map; return &map; }
};
inline unsigned SkColorGetR(uint32_t c) { return (c>>16)&255; }
inline unsigned SkColorGetG(uint32_t c) { return (c>>8)&255; }
inline unsigned SkColorGetB(uint32_t c) { return c&255; }

#endif
