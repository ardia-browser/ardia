#ifndef ARDIA_LINUX_AC_LINUX_TAB_MENU_H_
#define ARDIA_LINUX_AC_LINUX_TAB_MENU_H_

#include <map>
#include <string>
#include <vector>

#include "ardia/desktop/ac_desktop_tab_menu_policy.h"
#include "base/functional/callback.h"
#include "base/memory/scoped_refptr.h"
#include "base/memory/weak_ptr.h"
#include "base/values.h"

class GURL;
class SkBitmap;

namespace content {
class WebContents;
}

namespace gfx {
class Size;
}

namespace ardiacore::linux_app {

inline constexpr char kTabMenuExtensionsCapability[] =
    "ArdiaShell.tabMenuExtensions";

class TabMenuExtensions {
 public:
  using LiveTab = base::RepeatingCallback<content::WebContents*()>;
  using MenuReply = base::OnceCallback<void(base::DictValue)>;

  explicit TabMenuExtensions(LiveTab any_live_tab);
  TabMenuExtensions(const TabMenuExtensions&) = delete;
  TabMenuExtensions& operator=(const TabMenuExtensions&) = delete;
  ~TabMenuExtensions();

  void Menu(content::WebContents* contents, MenuReply done);
  base::DictValue Click(content::WebContents* contents,
                        const base::DictValue& args);

  struct Pending;

 private:
  void Resolve(scoped_refptr<Pending> pending, const ardia::desktop_tab_menu::Entry* entry);
  void Rasterize(scoped_refptr<Pending> pending,
                 const ardia::desktop_tab_menu::Entry* entry,
                 std::string data_url);
  void Rasterized(scoped_refptr<Pending> pending,
                  const ardia::desktop_tab_menu::Entry* entry,
                  std::string key,
                  int id,
                  int status,
                  const GURL& url,
                  const std::vector<SkBitmap>& bitmaps,
                  const std::vector<gfx::Size>& sizes);

  LiveTab any_live_tab_;
  std::map<std::string, std::string> rasterized_;
  base::WeakPtrFactory<TabMenuExtensions> weak_factory_{this};
};

}

#endif
