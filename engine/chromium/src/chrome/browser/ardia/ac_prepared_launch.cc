#include "chrome/browser/ardia/ac_prepared_launch.h"

#include <utility>

#include "base/no_destructor.h"
#include "base/scoped_observation.h"
#include "chrome/browser/ardia/ac_container_partitions.h"
#include "chrome/browser/ardia/ac_navigation_state.h"
#include "chrome/browser/lifetime/browser_shutdown.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/profiles/profile_observer.h"
#include "components/sessions/content/content_serialized_navigation_builder.h"
#include "content/public/browser/navigation_controller.h"
#include "content/public/browser/navigation_entry.h"
#include "content/public/browser/site_instance.h"
#include "content/public/browser/web_contents.h"
#include "ui/base/page_transition_types.h"
#include "url/gurl.h"

namespace ardia {
namespace {

class LaunchTab final : public ProfileObserver {
 public:
  void OnProfileWillBeDestroyed(Profile* profile) override {
    Reset();
  }

  void Reset() {
    observation.Reset();
    contents.reset();
  }

  base::ScopedObservation<Profile, ProfileObserver> observation{this};
  std::unique_ptr<content::WebContents> contents;
};

LaunchTab& PendingLaunch() {
  static base::NoDestructor<LaunchTab> pending;
  return *pending;
}

}

bool PrepareLaunchTab(Profile* profile,
                      const std::string& url,
                      const std::string& container,
                      const std::string& state) {
  if (!profile || profile->IsOffTheRecord() || profile->ShutdownStarted() ||
      browser_shutdown::HasShutdownStarted()) {
    return false;
  }
  auto decoded = DecodeRestoredTabState(state);
  if (!state.empty() && !decoded) {
    return false;
  }
  const GURL target = decoded
                          ? decoded->navigations[decoded->selected].virtual_url()
                          : GURL(url);
  if (!target.is_valid() || !target.SchemeIsHTTPOrHTTPS()) {
    return false;
  }
  scoped_refptr<content::SiteInstance> site;
  if (!container.empty()) {
    site = ContainerSiteInstance(profile, container, target);
    if (!site) {
      return false;
    }
  }
  content::WebContents::CreateParams params(profile, site.get());
  params.initially_hidden = true;
  auto contents = content::WebContents::Create(params);
  auto& controller = contents->GetController();
  if (decoded) {
    auto entries =
        sessions::ContentSerializedNavigationBuilder::ToNavigationEntries(
            decoded->navigations, profile);
    controller.Restore(decoded->selected, content::RestoreType::kRestored,
                       &entries);
    controller.LoadIfNecessary();
  } else {
    content::NavigationController::LoadURLParams load(target);
    load.transition_type = ui::PAGE_TRANSITION_TYPED;
    controller.LoadURLWithParams(load);
  }
  auto& pending = PendingLaunch();
  pending.Reset();
  pending.observation.Observe(profile);
  pending.contents = std::move(contents);
  return true;
}

std::unique_ptr<content::WebContents> TakeLaunchTab(
    Profile* profile,
    const std::string& container) {
  auto& pending = PendingLaunch();
  if (!profile || profile->ShutdownStarted() ||
      !pending.observation.IsObservingSource(profile) ||
      !IsInRequestedPartition(profile, container, pending.contents.get())) {
    return nullptr;
  }
  pending.observation.Reset();
  return std::move(pending.contents);
}

void DiscardLaunchTab(Profile* profile) {
  auto& pending = PendingLaunch();
  if (profile && pending.observation.IsObservingSource(profile)) {
    pending.Reset();
  }
}

}
