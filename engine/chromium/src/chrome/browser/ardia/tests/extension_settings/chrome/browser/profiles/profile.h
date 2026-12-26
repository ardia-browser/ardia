#pragma once
#include "base/memory/weak_ptr.h"
#include "content/public/browser/browser_context.h"
class Profile : public content::BrowserContext {
 public:
  base::WeakPtr<Profile> GetWeakPtr() { return weak_factory.GetWeakPtr(); }
  base::WeakPtrFactory<Profile> weak_factory{this};
};
