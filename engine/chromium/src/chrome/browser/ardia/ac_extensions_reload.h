// Copyright 2026 Ardia. Apache-2.0.

#ifndef CHROME_BROWSER_ARDIA_AC_EXTENSIONS_RELOAD_H_
#define CHROME_BROWSER_ARDIA_AC_EXTENSIONS_RELOAD_H_

#include "chrome/browser/ardia/ac_engine.h"

class Profile;

namespace base {
class FilePath;
}

namespace extensions {
class Extension;
}

namespace ardia {

void ReloadExtension(Profile* profile,
                     const extensions::Extension* extension,
                     const base::FilePath& requested_path,
                     Reply reply);

}

#endif
