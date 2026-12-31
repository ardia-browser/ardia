#pragma once
#include "ardia/core/ac_content_hooks.h"
#include "extensions/browser/extension_install_prompt_client.h"
#include "extensions/common/extension_id.h"
class BrowserWindowInterface;
class Profile;
namespace content { class WebContents; }
namespace extensions { class InstallPromptData; }
inline bool (*g_ardia_extension_install_prompt)(
    Profile*, content::WebContents*, const extensions::InstallPromptData&,
    extensions::ExtensionInstallPromptClient::DoneCallback*) = nullptr;
inline bool (*g_ardia_extension_side_panel)(
    BrowserWindowInterface*, content::WebContents*, const extensions::ExtensionId&, bool) = nullptr;
