#ifndef CHROME_BROWSER_ARDIA_AC_PREPARED_LAUNCH_H_
#define CHROME_BROWSER_ARDIA_AC_PREPARED_LAUNCH_H_

#include <memory>
#include <string>

class Profile;

namespace content {
class WebContents;
}

namespace ardia {

bool PrepareLaunchTab(Profile* profile,
                      const std::string& url,
                      const std::string& container,
                      const std::string& state);
std::unique_ptr<content::WebContents> TakeLaunchTab(
    Profile* profile,
    const std::string& container);
void DiscardLaunchTab(Profile* profile);

}

#endif
