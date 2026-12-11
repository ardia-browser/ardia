#ifndef ARDIA_DESKTOP_AC_DESKTOP_TAB_MENU_POLICY_H_
#define ARDIA_DESKTOP_AC_DESKTOP_TAB_MENU_POLICY_H_

#include <algorithm>
#include <cstdint>
#include <map>
#include <optional>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

namespace ardia::desktop_tab_menu {

inline constexpr int kIconSize = 16;

enum class ItemType { kNormal, kCheckbox, kRadio, kSeparator };

struct SourceItem {
  std::string id;
  std::string title;
  ItemType type = ItemType::kNormal;
  bool checked = false;
  bool enabled = true;
  bool visible = true;
  bool for_tab = false;
  std::map<int, std::string> icons;
  std::vector<SourceItem> children;
};

struct SourceExtension {
  std::string id;
  std::string name;
  int64_t installed = 0;
  std::vector<SourceItem> items;
};

struct Entry {
  std::string extension;
  std::string id;
  std::string title;
  ItemType type = ItemType::kNormal;
  bool checked = false;
  bool enabled = true;
  std::string icon;
  bool extension_icon = false;
  std::vector<Entry> children;
};

inline std::string_view TypeName(ItemType type) {
  switch (type) {
    case ItemType::kCheckbox:
      return "checkbox";
    case ItemType::kRadio:
      return "radio";
    case ItemType::kSeparator:
      return "separator";
    case ItemType::kNormal:
      break;
  }
  return "normal";
}

inline std::string PickIcon(const std::map<int, std::string>& icons) {
  if (icons.empty()) {
    return std::string();
  }
  auto fitting = icons.lower_bound(kIconSize);
  return fitting != icons.end() ? fitting->second : icons.rbegin()->second;
}

inline void TrimSeparators(std::vector<Entry>& entries) {
  std::vector<Entry> kept;
  kept.reserve(entries.size());
  for (Entry& entry : entries) {
    const bool separator = entry.type == ItemType::kSeparator;
    if (separator && (kept.empty() || kept.back().type == ItemType::kSeparator)) {
      continue;
    }
    kept.push_back(std::move(entry));
  }
  while (!kept.empty() && kept.back().type == ItemType::kSeparator) {
    kept.pop_back();
  }
  entries = std::move(kept);
}

inline std::vector<Entry> VisibleEntries(const std::string& extension,
                                         const std::vector<SourceItem>& items) {
  std::vector<Entry> entries;
  for (const SourceItem& item : items) {
    if (!item.visible || !item.for_tab) {
      continue;
    }
    Entry entry;
    entry.extension = extension;
    entry.id = item.id;
    entry.title = item.type == ItemType::kSeparator ? std::string() : item.title;
    entry.type = item.type;
    entry.checked = (item.type == ItemType::kCheckbox || item.type == ItemType::kRadio) && item.checked;
    entry.enabled = item.enabled;
    entry.icon = item.type == ItemType::kSeparator ? std::string() : PickIcon(item.icons);
    if (item.type == ItemType::kNormal) {
      entry.children = VisibleEntries(extension, item.children);
    }
    entries.push_back(std::move(entry));
  }
  TrimSeparators(entries);
  return entries;
}

inline std::vector<Entry> BuildMenu(std::vector<SourceExtension> extensions) {
  std::stable_sort(extensions.begin(), extensions.end(), [](const SourceExtension& a, const SourceExtension& b) {
    return a.installed != b.installed ? a.installed < b.installed : a.id < b.id;
  });
  std::vector<Entry> menu;
  for (const SourceExtension& extension : extensions) {
    std::vector<Entry> top = VisibleEntries(extension.id, extension.items);
    if (top.empty()) {
      continue;
    }
    if (top.size() == 1) {
      top.front().extension_icon = true;
      menu.push_back(std::move(top.front()));
      continue;
    }
    Entry group;
    group.extension = extension.id;
    group.title = extension.name;
    group.extension_icon = true;
    group.children = std::move(top);
    menu.push_back(std::move(group));
  }
  return menu;
}

inline const Entry* FindEntry(const std::vector<Entry>& entries, std::string_view extension, std::string_view id) {
  for (const Entry& entry : entries) {
    if (!entry.id.empty() && entry.extension == extension && entry.id == id) {
      return &entry;
    }
    if (const Entry* found = FindEntry(entry.children, extension, id)) {
      return found;
    }
  }
  return nullptr;
}

enum class IconKind { kNone, kData, kResource };

struct IconSource {
  IconKind kind = IconKind::kNone;
  std::string value;
};

inline IconSource ClassifyIcon(std::string_view path, std::string_view extension) {
  if (path.empty()) {
    return {};
  }
  if (path.starts_with("data:image/")) {
    return {IconKind::kData, std::string(path)};
  }
  const std::string own = "chrome-extension://" + std::string(extension) + "/";
  std::string_view relative = path;
  if (path.starts_with(own)) {
    relative = path.substr(own.size());
  } else if (const auto colon = path.find(':'); colon != std::string_view::npos) {
    const auto slash = path.find('/');
    if (slash == std::string_view::npos || colon < slash) {
      return {};
    }
  }
  relative = relative.substr(0, std::min(relative.find('?'), relative.find('#')));
  while (relative.starts_with("/") || relative.starts_with("./")) {
    relative.remove_prefix(relative.starts_with("/") ? 1 : 2);
  }
  if (relative.empty()) {
    return {};
  }
  return {IconKind::kResource, std::string(relative)};
}

inline std::string_view IconMimeType(std::string_view resource) {
  std::string lower(resource);
  std::transform(lower.begin(), lower.end(), lower.begin(), [](unsigned char c) {
    return static_cast<char>(c >= 'A' && c <= 'Z' ? c - 'A' + 'a' : c);
  });
  if (lower.ends_with(".svg")) {
    return "image/svg+xml";
  }
  if (lower.ends_with(".jpg") || lower.ends_with(".jpeg")) {
    return "image/jpeg";
  }
  if (lower.ends_with(".gif")) {
    return "image/gif";
  }
  if (lower.ends_with(".webp")) {
    return "image/webp";
  }
  if (lower.ends_with(".ico")) {
    return "image/x-icon";
  }
  if (lower.ends_with(".bmp")) {
    return "image/bmp";
  }
  return "image/png";
}

struct Click {
  int button = 0;
  bool shift = false;
  bool alt = false;
  bool ctrl = false;
  bool command = false;
};

inline std::optional<Click> ParseClick(std::optional<int> button, const std::vector<std::string>& modifiers) {
  Click click;
  click.button = button.value_or(0);
  if (click.button < 0 || click.button > 2) {
    return std::nullopt;
  }
  for (const std::string& modifier : modifiers) {
    if (modifier == "Shift") {
      click.shift = true;
    } else if (modifier == "Alt") {
      click.alt = true;
    } else if (modifier == "Ctrl" || modifier == "MacCtrl") {
      click.ctrl = true;
    } else if (modifier == "Command") {
      click.command = true;
    } else {
      return std::nullopt;
    }
  }
  return click;
}

}

#endif
