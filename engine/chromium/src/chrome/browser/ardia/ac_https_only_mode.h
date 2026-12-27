// Copyright 2026 Ardia. Apache-2.0.

#ifndef CHROME_BROWSER_ARDIA_AC_HTTPS_ONLY_MODE_H_
#define CHROME_BROWSER_ARDIA_AC_HTTPS_ONLY_MODE_H_

#include "chrome/browser/profiles/profile.h"
#include "chrome/common/pref_names.h"
#include "components/prefs/pref_service.h"

namespace ardia {

inline bool HttpsOnlyMode(Profile* profile) {
  return profile &&
         profile->GetPrefs()->GetBoolean(prefs::kHttpsOnlyModeEnabled);
}

inline void SetHttpsOnlyMode(Profile* profile, bool on) {
  if (!profile) {
    return;
  }
  PrefService* service = profile->GetPrefs();
  service->SetBoolean(prefs::kHttpsFirstBalancedMode, !on);
  service->SetBoolean(prefs::kHttpsOnlyModeEnabled, on);
}

}

#endif
