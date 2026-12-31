#pragma once
#include <string>
#include "base/memory/ref_counted.h"
#include "content/public/browser/site_instance.h"
#include "url/gurl.h"
class Profile;
namespace content { class WebContents; }
namespace ardia {
inline bool g_container_site_available = true;
inline bool g_in_requested_partition = true;
inline std::string g_last_container_requested;
inline scoped_refptr<content::SiteInstance> ContainerSiteInstance(Profile*, const std::string& container, const GURL&) {
  g_last_container_requested = container;
  return g_container_site_available ? base::MakeRefCounted<content::SiteInstance>(container) : nullptr;
}
inline bool ClaimPageForContainer(Profile*, const std::string& container, content::WebContents*) {
  g_last_container_requested = container;
  return g_in_requested_partition;
}
}
