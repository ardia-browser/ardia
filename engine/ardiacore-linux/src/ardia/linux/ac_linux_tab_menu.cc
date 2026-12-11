#include "ardia/linux/ac_linux_tab_menu.h"

#include <cstdint>
#include <limits>
#include <optional>
#include <utility>

#include "base/base64.h"
#include "base/files/file_util.h"
#include "base/functional/bind.h"
#include "base/hash/sha1.h"
#include "base/memory/ref_counted.h"
#include "base/memory/ref_counted_memory.h"
#include "base/strings/string_number_conversions.h"
#include "base/task/single_thread_task_runner.h"
#include "base/task/thread_pool.h"
#include "base/time/time.h"
#include "chrome/browser/extensions/menu_manager.h"
#include "chrome/browser/profiles/profile.h"
#include "content/public/browser/context_menu_params.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "extensions/browser/extension_prefs.h"
#include "extensions/browser/extension_registry.h"
#include "extensions/browser/extension_util.h"
#include "extensions/common/extension.h"
#include "extensions/common/extension_resource.h"
#include "third_party/skia/include/core/SkBitmap.h"
#include "ui/events/event_constants.h"
#include "ui/gfx/codec/png_codec.h"
#include "ui/gfx/geometry/size.h"
#include "ui/gfx/image/image.h"
#include "url/gurl.h"

namespace ardiacore::linux_app {

namespace policy = ardia::desktop_tab_menu;
using extensions::MenuItem;

namespace {

constexpr base::TimeDelta kIconWait = base::Milliseconds(100);
constexpr size_t kMaxIconBytes = 512 * 1024;
constexpr size_t kMaxRasterized = 256;
constexpr char kPngDataPrefix[] = "data:image/png;base64,";

struct Collected {
  std::vector<policy::SourceExtension> extensions;
  std::map<std::pair<std::string, std::string>, MenuItem::Id> ids;
};

std::string IdText(const MenuItem::Id& id) {
  return id.string_uid.empty() ? base::NumberToString(id.uid) : id.string_uid;
}

policy::ItemType TypeOf(MenuItem::Type type) {
  switch (type) {
    case MenuItem::CHECKBOX:
      return policy::ItemType::kCheckbox;
    case MenuItem::RADIO:
      return policy::ItemType::kRadio;
    case MenuItem::SEPARATOR:
      return policy::ItemType::kSeparator;
    case MenuItem::NORMAL:
      break;
  }
  return policy::ItemType::kNormal;
}

policy::SourceItem Describe(MenuItem* item,
                            const std::string& extension,
                            bool off_the_record,
                            bool can_cross_incognito,
                            Collected& collected) {
  policy::SourceItem source;
  source.id = IdText(item->id());
  source.title = item->title();
  source.type = TypeOf(item->type());
  source.checked = item->checked();
  source.enabled = item->enabled();
  source.visible = item->visible();
  source.for_tab = item->contexts().Contains(MenuItem::TAB) &&
                   (item->id().incognito == off_the_record ||
                    can_cross_incognito);
  source.icons = item->icons();
  collected.ids.emplace(std::make_pair(extension, source.id), item->id());
  for (const auto& child : item->children()) {
    source.children.push_back(Describe(child.get(), extension, off_the_record,
                                       can_cross_incognito, collected));
  }
  return source;
}

int64_t InstalledAt(extensions::ExtensionPrefs* prefs, const std::string& id) {
  std::string text;
  int64_t value = 0;
  if (prefs && prefs->ReadPrefAsString(id, "first_install_time", &text) &&
      base::StringToInt64(text, &value)) {
    return value;
  }
  return std::numeric_limits<int64_t>::max();
}

Collected Collect(Profile* profile) {
  Collected collected;
  extensions::MenuManager* manager = extensions::MenuManager::Get(profile);
  if (!manager) {
    return collected;
  }
  auto* registry = extensions::ExtensionRegistry::Get(profile);
  auto* prefs = extensions::ExtensionPrefs::Get(profile);
  const bool off_the_record = profile->IsOffTheRecord();
  for (const MenuItem::ExtensionKey& key : manager->ExtensionIds()) {
    if (key.extension_id.empty() || key.webview_instance_id != 0) {
      continue;
    }
    const extensions::Extension* extension =
        registry->enabled_extensions().GetByID(key.extension_id);
    const MenuItem::OwnedList* items = manager->MenuItems(key);
    if (!extension || !items || items->empty()) {
      continue;
    }
    const bool can_cross_incognito =
        extensions::util::CanCrossIncognito(extension, profile);
    policy::SourceExtension source;
    source.id = extension->id();
    source.name = extension->name();
    source.installed = InstalledAt(prefs, extension->id());
    for (const auto& item : *items) {
      source.items.push_back(Describe(item.get(), source.id, off_the_record,
                                      can_cross_incognito, collected));
    }
    collected.extensions.push_back(std::move(source));
  }
  return collected;
}

std::optional<std::string> PngDataUrl(const SkBitmap& bitmap) {
  if (bitmap.drawsNothing()) {
    return std::nullopt;
  }
  std::optional<std::vector<uint8_t>> png =
      gfx::PNGCodec::EncodeBGRASkBitmap(bitmap, false);
  if (!png) {
    return std::nullopt;
  }
  return kPngDataPrefix + base::Base64Encode(*png);
}

std::optional<std::string> ReadIcon(extensions::ExtensionResource resource,
                                    std::string mime_type) {
  const base::FilePath& path = resource.GetFilePath();
  std::string bytes;
  if (path.empty() ||
      !base::ReadFileToStringWithMaxSize(path, &bytes, kMaxIconBytes) ||
      bytes.empty()) {
    return std::nullopt;
  }
  return "data:" + mime_type + ";base64," + base::Base64Encode(bytes);
}

base::DictValue Error(std::string_view message) {
  base::DictValue result;
  result.Set("error", message);
  return result;
}

bool HasLiveFrame(content::WebContents* contents) {
  content::RenderFrameHost* frame =
      contents ? contents->GetPrimaryMainFrame() : nullptr;
  return frame && frame->IsRenderFrameLive();
}

}

struct TabMenuExtensions::Pending : base::RefCounted<Pending> {
  std::vector<policy::Entry> entries;
  std::map<const policy::Entry*, std::string> icons;
  int waiting = 0;
  MenuReply done;
  base::WeakPtr<content::WebContents> tab;
  raw_ptr<Profile> profile = nullptr;

  base::Value ToValue(const policy::Entry& entry) const {
    base::DictValue item;
    item.Set("extension", entry.extension);
    item.Set("id", entry.id);
    item.Set("title", entry.title);
    item.Set("type", policy::TypeName(entry.type));
    item.Set("checked", entry.checked);
    item.Set("enabled", entry.enabled);
    auto icon = icons.find(&entry);
    item.Set("icon", icon != icons.end() ? base::Value(icon->second)
                                         : base::Value());
    base::ListValue children;
    for (const policy::Entry& child : entry.children) {
      children.Append(ToValue(child));
    }
    item.Set("children", std::move(children));
    return base::Value(std::move(item));
  }

  void Finish() {
    if (!done) {
      return;
    }
    base::ListValue items;
    for (const policy::Entry& entry : entries) {
      items.Append(ToValue(entry));
    }
    base::DictValue result;
    result.Set("items", std::move(items));
    std::move(done).Run(std::move(result));
  }

  void Settled() {
    if (--waiting == 0) {
      Finish();
    }
  }

 private:
  friend class base::RefCounted<Pending>;
  ~Pending() = default;
};

TabMenuExtensions::TabMenuExtensions(LiveTab any_live_tab)
    : any_live_tab_(std::move(any_live_tab)) {}

TabMenuExtensions::~TabMenuExtensions() = default;

void TabMenuExtensions::Menu(content::WebContents* contents, MenuReply done) {
  Profile* profile = Profile::FromBrowserContext(contents->GetBrowserContext());
  auto pending = base::MakeRefCounted<Pending>();
  pending->done = std::move(done);
  pending->tab = contents->GetWeakPtr();
  pending->profile = profile;
  pending->entries = policy::BuildMenu(Collect(profile).extensions);
  pending->waiting = 1;
  std::vector<const policy::Entry*> walk;
  for (const policy::Entry& entry : pending->entries) {
    walk.push_back(&entry);
  }
  while (!walk.empty()) {
    const policy::Entry* entry = walk.back();
    walk.pop_back();
    for (const policy::Entry& child : entry->children) {
      walk.push_back(&child);
    }
    Resolve(pending, entry);
  }
  if (pending->waiting > 1) {
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostDelayedTask(
        FROM_HERE, base::BindOnce(&Pending::Finish, pending), kIconWait);
  }
  pending->Settled();
}

void TabMenuExtensions::Resolve(scoped_refptr<Pending> pending,
                                const policy::Entry* entry) {
  if (entry->type == policy::ItemType::kSeparator) {
    return;
  }
  if (entry->extension_icon) {
    gfx::Image image =
        extensions::MenuManager::Get(pending->profile)
            ->GetIconForExtensionKey(MenuItem::ExtensionKey(entry->extension));
    if (!image.IsEmpty()) {
      if (std::optional<std::string> url = PngDataUrl(*image.ToSkBitmap())) {
        pending->icons[entry] = std::move(*url);
        return;
      }
    }
  }
  const policy::IconSource source =
      policy::ClassifyIcon(entry->icon, entry->extension);
  if (source.kind == policy::IconKind::kData) {
    Rasterize(std::move(pending), entry, source.value);
    return;
  }
  if (source.kind != policy::IconKind::kResource) {
    return;
  }
  const extensions::Extension* extension =
      extensions::ExtensionRegistry::Get(pending->profile)
          ->enabled_extensions()
          .GetByID(entry->extension);
  if (!extension) {
    return;
  }
  ++pending->waiting;
  base::ThreadPool::PostTaskAndReplyWithResult(
      FROM_HERE, {base::MayBlock(), base::TaskPriority::USER_BLOCKING},
      base::BindOnce(&ReadIcon, extension->GetResource(source.value),
                     std::string(policy::IconMimeType(source.value))),
      base::BindOnce(
          [](base::WeakPtr<TabMenuExtensions> self,
             scoped_refptr<Pending> pending, const policy::Entry* entry,
             std::optional<std::string> data_url) {
            if (self && data_url) {
              self->Rasterize(pending, entry, std::move(*data_url));
            }
            pending->Settled();
          },
          weak_factory_.GetWeakPtr(), pending, entry));
}

void TabMenuExtensions::Rasterize(scoped_refptr<Pending> pending,
                                  const policy::Entry* entry,
                                  std::string data_url) {
  std::string key = base::SHA1HashString(data_url);
  if (auto cached = rasterized_.find(key); cached != rasterized_.end()) {
    if (!cached->second.empty()) {
      pending->icons[entry] = cached->second;
    }
    return;
  }
  content::WebContents* renderer = pending->tab.get();
  if (!HasLiveFrame(renderer)) {
    renderer = any_live_tab_ ? any_live_tab_.Run() : nullptr;
  }
  if (!HasLiveFrame(renderer)) {
    return;
  }
  ++pending->waiting;
  renderer->DownloadImage(
      GURL(data_url), false, gfx::Size(policy::kIconSize, policy::kIconSize),
      policy::kIconSize, false,
      base::BindOnce(&TabMenuExtensions::Rasterized,
                     weak_factory_.GetWeakPtr(), pending, entry,
                     std::move(key)));
}

void TabMenuExtensions::Rasterized(scoped_refptr<Pending> pending,
                                   const policy::Entry* entry,
                                   std::string key,
                                   int id,
                                   int status,
                                   const GURL& url,
                                   const std::vector<SkBitmap>& bitmaps,
                                   const std::vector<gfx::Size>& sizes) {
  std::string icon;
  for (const SkBitmap& bitmap : bitmaps) {
    if (std::optional<std::string> png = PngDataUrl(bitmap)) {
      icon = std::move(*png);
      break;
    }
  }
  if (rasterized_.size() >= kMaxRasterized) {
    rasterized_.clear();
  }
  rasterized_[key] = icon;
  if (!icon.empty()) {
    pending->icons[entry] = std::move(icon);
  }
  pending->Settled();
}

base::DictValue TabMenuExtensions::Click(content::WebContents* contents,
                                         const base::DictValue& args) {
  const std::string* extension = args.FindString("extension");
  const std::string* id = args.FindString("id");
  if (!extension || !id) {
    return Error("extensionMenuClick takes an extension and an id");
  }
  std::optional<int> button;
  if (const base::Value* value = args.Find("button")) {
    if (!value->is_int()) {
      return Error("button is 0, 1 or 2");
    }
    button = value->GetInt();
  }
  std::vector<std::string> modifiers;
  if (const base::Value* value = args.Find("modifiers")) {
    if (!value->is_list()) {
      return Error("modifiers is a list of key names");
    }
    for (const base::Value& modifier : value->GetList()) {
      if (!modifier.is_string()) {
        return Error("modifiers is a list of key names");
      }
      modifiers.push_back(modifier.GetString());
    }
  }
  const std::optional<policy::Click> click =
      policy::ParseClick(button, modifiers);
  if (!click) {
    return Error("bad button or modifiers");
  }
  Profile* profile = Profile::FromBrowserContext(contents->GetBrowserContext());
  Collected collected = Collect(profile);
  const std::vector<policy::Entry> entries =
      policy::BuildMenu(std::move(collected.extensions));
  const policy::Entry* entry = policy::FindEntry(entries, *extension, *id);
  auto item_id = collected.ids.find(std::make_pair(*extension, *id));
  if (!entry || item_id == collected.ids.end()) {
    return Error("no such menu item on this tab");
  }
  if (entry->type == policy::ItemType::kSeparator || !entry->children.empty()) {
    return Error("the menu item can't be clicked");
  }
  if (!entry->enabled) {
    return Error("the menu item is disabled");
  }
  int flags = click->button == 1   ? ui::EF_MIDDLE_MOUSE_BUTTON
              : click->button == 2 ? ui::EF_RIGHT_MOUSE_BUTTON
                                   : ui::EF_LEFT_MOUSE_BUTTON;
  if (click->shift) {
    flags |= ui::EF_SHIFT_DOWN;
  }
  if (click->alt) {
    flags |= ui::EF_ALT_DOWN;
  }
  if (click->ctrl) {
    flags |= ui::EF_CONTROL_DOWN;
  }
  if (click->command) {
    flags |= ui::EF_COMMAND_DOWN;
  }
  content::ContextMenuParams params;
  params.page_url = contents->GetLastCommittedURL();
  extensions::MenuManager::Get(profile)->ExecuteCommand(
      profile, contents, nullptr, params, item_id->second, flags);
  base::DictValue result;
  result.Set("ok", true);
  return result;
}

}
