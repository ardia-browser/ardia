// Copyright 2026 Ardia. Apache-2.0.

#include "chrome/browser/ardia/ac_engine.h"

#include <algorithm>
#include <deque>
#include <map>
#include <optional>
#include <set>
#include <string>
#include <string_view>
#include <utility>

#include "base/base64.h"
#include "base/functional/bind.h"
#include "base/memory/raw_ptr.h"
#include "base/memory/weak_ptr.h"
#include "base/scoped_observation.h"
#include "base/strings/string_number_conversions.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/sequenced_task_runner.h"
#include "base/time/time.h"
#include "base/timer/timer.h"
#include "chrome/browser/extensions/api/side_panel/side_panel_service.h"
#include "chrome/browser/extensions/context_menu_matcher.h"
#include "chrome/browser/extensions/extension_action_dispatcher.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/toolbar/toolbar_actions_model.h"
#include "content/public/browser/context_menu_params.h"
#include "content/public/browser/web_contents.h"
#include "crypto/hash.h"
#include "extensions/browser/extension_action.h"
#include "extensions/browser/extension_action_manager.h"
#include "extensions/browser/extension_registry.h"
#include "extensions/browser/extension_registry_observer.h"
#include "extensions/browser/extension_util.h"
#include "extensions/browser/unloaded_extension_reason.h"
#include "extensions/common/extension.h"
#include "third_party/skia/include/core/SkBitmap.h"
#include "third_party/skia/include/core/SkPixelRef.h"
#include "ui/gfx/codec/png_codec.h"
#include "ui/gfx/image/image.h"
#include "ui/gfx/image/image_skia.h"
#include "ui/gfx/image/image_skia_rep.h"
#include "ui/gfx/text_utils.h"
#include "ui/menus/simple_menu_model.h"

namespace ardia {
namespace {

class ActionIcons : public ProfileState {
 public:
  using ProfileState::ProfileState;

  std::string Encode(const SkBitmap& bitmap) {
    constexpr int kMaxSide = 128;
    constexpr size_t kMaxIcons = 32;
    const bool cacheable = bitmap.pixelRef() && bitmap.isImmutable() &&
                           bitmap.pixelRef()->height() <= kMaxSide &&
                           bitmap.rowBytes() <= 4 * kMaxSide;
    if (cacheable) {
      for (const auto& [saved, url] : icons_) {
        if (saved.pixelRef() == bitmap.pixelRef() &&
            saved.getPixels() == bitmap.getPixels() &&
            saved.rowBytes() == bitmap.rowBytes() &&
            saved.info() == bitmap.info()) {
          return url;
        }
      }
    }
    auto png = gfx::PNGCodec::EncodeBGRASkBitmap(bitmap, false);
    if (!png) {
      return {};
    }
    std::string url = "data:image/png;base64," + base::Base64Encode(*png);
    if (cacheable) {
      if (icons_.size() == kMaxIcons) {
        icons_.pop_back();
      }
      icons_.emplace_front(bitmap, url);
    }
    return url;
  }

 private:
  std::deque<std::pair<SkBitmap, std::string>> icons_;
};

using extensions::MenuItem;

bool MatchesAction(extensions::ActionInfo::Type type, const MenuItem* item) {
  using Type = extensions::ActionInfo::Type;
  const auto& contexts = item->contexts();
  return (item->type() != MenuItem::SEPARATOR || item->visible()) &&
         (contexts.Contains(MenuItem::ALL) ||
          (type == Type::kAction && contexts.Contains(MenuItem::ACTION)) ||
          (type == Type::kBrowser && contexts.Contains(MenuItem::BROWSER_ACTION)) ||
          (type == Type::kPage && contexts.Contains(MenuItem::PAGE_ACTION)));
}

std::string MenuKey(const MenuItem::Id& id) {
  const auto digest = crypto::hash::Sha256(id.string_uid);
  return (id.incognito ? "i" : "r") + base::NumberToString(id.uid) + ":" +
         base::HexEncode(digest);
}

struct ActionMenu {
  const std::map<int, MenuItem::Id> ids;
  std::string_view command;
  std::optional<int> selected;

  base::ListValue Read(extensions::ContextMenuMatcher& matcher,
                       ui::MenuModel& model,
                       bool enabled,
                       int depth) {
    base::ListValue items;
    bool separator = false;
    for (size_t i = 0; i < model.GetItemCount(); ++i) {
      if (model.GetTypeAt(i) == ui::MenuModel::TYPE_SEPARATOR) {
        separator = !items.empty();
        continue;
      }
      const int id = model.GetCommandIdAt(i);
      const auto found = ids.find(id);
      if (found == ids.end() || !matcher.IsCommandIdVisible(id)) {
        continue;
      }
      const bool active = enabled && matcher.IsCommandIdEnabled(id);
      const std::string key = MenuKey(found->second);
      base::DictValue row;
      if (auto* submenu = model.GetSubmenuModelAt(i)) {
        constexpr int kMaxWrappedMenuLevels = (32 - 1) / 2;
        if (depth + 1 >= kMaxWrappedMenuLevels) {
          continue;
        }
        auto children = Read(matcher, *submenu, active, depth + 1);
        if (children.empty()) {
          continue;
        }
        row.Set("children", std::move(children));
      } else if (active && key == command) {
        selected = id;
      }
      if (separator) {
        items.Append(base::DictValue().Set("kind", "separator"));
        separator = false;
      }
      row.Set("kind", "item");
      row.Set("key", key);
      row.Set("title", base::UTF16ToUTF8(
                           gfx::RemoveAccelerator(model.GetLabelAt(i))));
      row.Set("enabled", active);
      row.Set("checked", matcher.IsCommandIdChecked(id));
      items.Append(std::move(row));
    }
    return items;
  }
};

class ActionWatch : public ProfileState,
                    public extensions::ExtensionActionDispatcher::Observer,
                    public extensions::SidePanelService::Observer,
                    public extensions::ExtensionRegistryObserver,
                    public ToolbarActionsModel::Observer {
 public:
  explicit ActionWatch(Profile* profile)
      : ProfileState(profile),
        dispatcher_(extensions::ExtensionActionDispatcher::Get(profile)),
        side_panels_(extensions::SidePanelService::Get(profile)) {
    if (dispatcher_) {
      dispatcher_->AddObserver(this);
    }
    if (side_panels_) {
      side_panels_->AddObserver(this);
    }
    if (auto* registry = extensions::ExtensionRegistry::Get(profile)) {
      registry_observation_.Observe(registry);
    }
    if (auto* toolbar = ToolbarActionsModel::Get(profile)) {
      toolbar_observation_.Observe(toolbar);
    }
  }

  ~ActionWatch() override { Release(); }

 private:
  void Release() override {
    OnShuttingDown();
    if (side_panels_) {
      side_panels_->RemoveObserver(this);
      side_panels_ = nullptr;
    }
    registry_observation_.Reset();
    toolbar_observation_.Reset();
    registry_timer_.Stop();
    pending_changes_.clear();
    weak_factory_.InvalidateWeakPtrs();
  }

  void OnExtensionActionUpdated(
      extensions::ExtensionAction* extension_action,
      content::WebContents*,
      content::BrowserContext*) override {
    if (!extension_action) {
      return;
    }
    pending_actions_.insert(extension_action->extension_id());
    if (!action_timer_.IsRunning()) {
      const auto delay = std::max(base::TimeDelta(),
                                  next_action_ - base::TimeTicks::Now());
      action_timer_.Start(FROM_HERE, delay,
                          base::BindOnce(&ActionWatch::EmitActions,
                                         weak_factory_.GetWeakPtr()));
    }
  }

  void EmitActions() {
    next_action_ = base::TimeTicks::Now() + base::Milliseconds(50);
    auto weak = weak_factory_.GetWeakPtr();
    for (const auto& id : std::exchange(pending_actions_, {})) {
      if (!weak) {
        return;
      }
      Emit(id, "action");
    }
  }

  void OnShuttingDown() override {
    action_timer_.Stop();
    pending_actions_.clear();
    if (dispatcher_) {
      dispatcher_->RemoveObserver(this);
      dispatcher_ = nullptr;
    }
  }

  void OnPanelOptionsChanged(
      const extensions::ExtensionId& extension_id,
      const extensions::api::side_panel::PanelOptions& updated_options)
      override {
    Changed(extension_id, "sidePanel");
  }

  void OnSidePanelServiceShutdown() override {
    if (side_panels_) {
      side_panels_->RemoveObserver(this);
      side_panels_ = nullptr;
    }
  }

  void OnExtensionInstalled(content::BrowserContext*,
                            const extensions::Extension* extension,
                            bool is_update) override {
    RegistryChanged(extension->id(), is_update ? "updated" : "installed");
  }

  void OnExtensionLoaded(content::BrowserContext*,
                         const extensions::Extension* extension) override {
    RegistryChanged(extension->id(), "loaded");
  }

  void OnExtensionUnloaded(content::BrowserContext*,
                           const extensions::Extension* extension,
                           extensions::UnloadedExtensionReason reason) override {
    if (reason != extensions::UnloadedExtensionReason::PROFILE_SHUTDOWN) {
      const bool updating =
          reason == extensions::UnloadedExtensionReason::UPDATE;
      InvalidateInstallNotice(extension->id(), updating ? "update" : "unload");
      RegistryChanged(extension->id(), "unloaded");
    }
  }

  void OnExtensionUninstalled(content::BrowserContext*,
                              const extensions::Extension* extension,
                              extensions::UninstallReason) override {
    InvalidateInstallNotice(extension->id(), "uninstall");
    RegistryChanged(extension->id(), "uninstalled");
  }

  void OnShutdown(extensions::ExtensionRegistry* registry) override {
    registry_observation_.Reset();
  }

  void OnToolbarModelInitialized() override { Changed({}, "registry"); }

  void OnToolbarPinnedActionsChanged() override { Changed({}, "registry"); }

  void OnToolbarActionAdded(const ToolbarActionsModel::ActionId&) override {}
  void OnToolbarActionRemoved(const ToolbarActionsModel::ActionId&) override {}
  void OnToolbarActionUpdated(const ToolbarActionsModel::ActionId&) override {}

  void OnToolbarActionsModelShutdown() override {
    toolbar_observation_.Reset();
  }

  void InvalidateInstallNotice(const extensions::ExtensionId& extension_id,
                               const char* reason) {
    ardia::Emit("extensionInstallInvalidated", profile(),
                base::DictValue().Set("id", extension_id).Set("reason", reason));
  }

  void RegistryChanged(const extensions::ExtensionId& id, const char* event) {
    auto [change, inserted] = pending_changes_.try_emplace(id, event);
    if (!inserted && !(std::string_view(event) == "loaded" &&
                       (change->second == "installed" || change->second == "updated"))) {
      change->second = event;
    }
    if (!registry_timer_.IsRunning()) {
      registry_timer_.Start(FROM_HERE, base::Milliseconds(50),
                            base::BindOnce(&ActionWatch::EmitRegistryChange,
                                           weak_factory_.GetWeakPtr()));
    }
  }

  void EmitRegistryChange() {
    base::DictValue payload;
    base::ListValue changes;
    if (pending_changes_.size() == 1) {
      const auto& [id, event] = *pending_changes_.begin();
      payload.Set("id", id);
      payload.Set("event", event);
    }
    for (const auto& [id, event] : pending_changes_) {
      changes.Append(base::Value(base::DictValue().Set("id", id).Set("event", event)));
    }
    pending_changes_.clear();
    payload.Set("changes", base::Value(std::move(changes)));
    ardia::Emit("extensions.changed", profile(), std::move(payload));
  }

  void Changed(const extensions::ExtensionId& extension_id, const char* kind) {
    base::SequencedTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(&ActionWatch::Emit, weak_factory_.GetWeakPtr(),
                                  extension_id, std::string(kind)));
  }

  void Emit(const extensions::ExtensionId& extension_id,
            const std::string& kind) {
    ardia::Emit("extensions.action", profile(),
                base::DictValue().Set("id", extension_id).Set("kind", kind));
  }

  base::OneShotTimer action_timer_;
  base::TimeTicks next_action_;
  std::set<extensions::ExtensionId> pending_actions_;
  base::OneShotTimer registry_timer_;
  std::map<extensions::ExtensionId, std::string> pending_changes_;
  raw_ptr<extensions::ExtensionActionDispatcher> dispatcher_;
  raw_ptr<extensions::SidePanelService> side_panels_;
  base::ScopedObservation<extensions::ExtensionRegistry,
                          extensions::ExtensionRegistryObserver>
      registry_observation_{this};
  base::ScopedObservation<ToolbarActionsModel, ToolbarActionsModel::Observer>
      toolbar_observation_{this};
  base::WeakPtrFactory<ActionWatch> weak_factory_{this};
};

}

std::string ExtensionActionIcon(content::BrowserContext* context,
                                extensions::ExtensionAction* action,
                                int tab_id) {
  gfx::Image icon = action->GetExplicitlySetIcon(tab_id);
  if (icon.IsEmpty()) {
    icon = action->GetDeclarativeIcon(tab_id);
  }
  if (icon.IsEmpty()) {
    return {};
  }
  const auto& rep = icon.ToImageSkia()->GetRepresentation(2.0f);
  return StateFor<ActionIcons>(Profile::FromBrowserContext(context))
      .Encode(rep.GetBitmap());
}

base::ListValue ExtensionActionMenu(content::WebContents* contents,
                                    const std::string& extension_id,
                                    const std::string& command) {
  if (!contents || extension_id.empty()) {
    return {};
  }
  auto* context = contents->GetBrowserContext();
  auto* extension = extensions::ExtensionRegistry::Get(context)
                        ->enabled_extensions().GetByID(extension_id);
  if (!extension || !extensions::MenuManager::Get(context) ||
      (context->IsOffTheRecord() &&
       !extensions::util::IsIncognitoEnabled(extension, context))) {
    return {};
  }
  auto* action = extensions::ExtensionActionManager::Get(context)
                     ->GetExtensionAction(*extension);
  if (!action) {
    return {};
  }
  ui::SimpleMenuModel model(nullptr);
  extensions::ContextMenuMatcher matcher(
      context, nullptr, &model,
      base::BindRepeating(&MatchesAction, action->action_type()));
  int index = 0;
  matcher.AppendExtensionItems(MenuItem::ExtensionKey(extension_id), u"", &index,
                               true);
  ActionMenu menu{matcher.extension_item_map(), command, std::nullopt};
  auto items = menu.Read(matcher, model, true, 0);
  if (command.empty()) {
    return items;
  }
  if (menu.selected) {
    matcher.ExecuteCommand(*menu.selected, contents, nullptr,
                           content::ContextMenuParams());
  }
  return {};
}

void WatchExtensionActions(Profile* profile) {
  StateFor<ActionWatch>(profile);
}

}

AC_PROFILE_CALL(ac_extensions_watch_actions) {
  ardia::WatchExtensionActions(call.profile());
  call.TakeReply().Ok();
}
