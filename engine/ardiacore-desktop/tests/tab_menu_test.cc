#include <iostream>
#include <string>
#include <string_view>
#include <vector>

#include "ardia/desktop/ac_desktop_tab_menu_policy.h"

namespace menu = ardia::desktop_tab_menu;
using menu::Entry;
using menu::IconKind;
using menu::ItemType;
using menu::SourceExtension;
using menu::SourceItem;

namespace {

int failures = 0;

void Expect(bool ok, std::string_view what, int line) {
  if (ok) return;
  ++failures;
  std::cerr << "tab_menu_test.cc:" << line << ": expected " << what << "\n";
}

#define EXPECT(condition) Expect((condition), #condition, __LINE__)

SourceItem Tab(std::string id, std::string title, ItemType type = ItemType::kNormal) {
  SourceItem item;
  item.id = std::move(id);
  item.title = std::move(title);
  item.type = type;
  item.for_tab = true;
  return item;
}

std::vector<std::string> Ids(const std::vector<Entry>& entries) {
  std::vector<std::string> ids;
  for (const Entry& entry : entries) ids.push_back(entry.id.empty() ? "<" + entry.title + ">" : entry.id);
  return ids;
}

void OnlyTabItemsThatAreVisibleAppear() {
  SourceItem everywhere = Tab("all", "All");
  everywhere.for_tab = false;
  SourceItem hidden = Tab("hidden", "Hidden");
  hidden.visible = false;
  const auto built = menu::BuildMenu({{.id = "a", .name = "A", .items = {Tab("one", "One"), everywhere, hidden}}});
  EXPECT(Ids(built) == std::vector<std::string>{"one"});
}

void ASingleTopLevelItemStandsAloneWithTheExtensionIcon() {
  SourceItem parent = Tab("parent", "Move");
  parent.children = {Tab("g1", "Group 1"), Tab("g2", "Group 2")};
  const auto built = menu::BuildMenu({{.id = "a", .name = "A", .items = {parent}}});
  EXPECT(built.size() == 1);
  EXPECT(built[0].id == "parent" && built[0].extension_icon);
  EXPECT(Ids(built[0].children) == (std::vector<std::string>{"g1", "g2"}));
  EXPECT(!built[0].children[0].extension_icon);
}

void SeveralTopLevelItemsGoUnderTheExtensionName() {
  const auto built = menu::BuildMenu({{.id = "b", .name = "Bee", .items = {Tab("x", "X"), Tab("y", "Y")}}});
  EXPECT(built.size() == 1);
  EXPECT(built[0].id.empty() && built[0].title == "Bee" && built[0].extension == "b" && built[0].extension_icon);
  EXPECT(Ids(built[0].children) == (std::vector<std::string>{"x", "y"}));
  EXPECT(built[0].children[0].extension == "b");
}

void ExtensionsFollowInstallOrder() {
  const auto built = menu::BuildMenu({{.id = "late", .name = "Late", .installed = 20, .items = {Tab("l", "L")}},
                                      {.id = "early", .name = "Early", .installed = 10, .items = {Tab("e", "E")}},
                                      {.id = "none", .name = "None", .installed = 5, .items = {}}});
  EXPECT(Ids(built) == (std::vector<std::string>{"e", "l"}));
}

void SeparatorsAreTrimmed() {
  SourceItem parent = Tab("p", "P");
  parent.children = {Tab("s0", "", ItemType::kSeparator), Tab("a", "A"), Tab("s1", "", ItemType::kSeparator),
                     Tab("s2", "", ItemType::kSeparator), Tab("b", "B"), Tab("s3", "", ItemType::kSeparator)};
  const auto built = menu::BuildMenu({{.id = "a", .name = "A", .items = {parent}}});
  EXPECT(Ids(built[0].children) == (std::vector<std::string>{"a", "s1", "b"}));
  EXPECT(built[0].children[1].title.empty());
}

void ChecksOnlyStickToCheckablesAndChildrenOnlyToNormalItems() {
  SourceItem normal = Tab("n", "N");
  normal.checked = true;
  SourceItem box = Tab("c", "C", ItemType::kCheckbox);
  box.checked = true;
  box.children = {Tab("child", "Child")};
  SourceItem off = Tab("d", "D");
  off.enabled = false;
  const auto built = menu::BuildMenu({{.id = "a", .name = "A", .items = {normal, box, off}}});
  const auto& items = built[0].children;
  EXPECT(!items[0].checked && items[1].checked && items[1].children.empty() && !items[2].enabled);
  EXPECT(menu::TypeName(items[1].type) == "checkbox");
}

void TitlesKeepPercentS() {
  const auto built = menu::BuildMenu({{.id = "a", .name = "A", .items = {Tab("t", "Search %s")}}});
  EXPECT(built[0].title == "Search %s");
}

void FindEntrySkipsTheGroupAndMatchesTheExtension() {
  const auto built = menu::BuildMenu({{.id = "a", .name = "A", .items = {Tab("x", "X"), Tab("y", "Y")}},
                                      {.id = "b", .name = "B", .items = {Tab("x", "Other X")}}});
  EXPECT(menu::FindEntry(built, "a", "y") && menu::FindEntry(built, "a", "y")->title == "Y");
  EXPECT(menu::FindEntry(built, "b", "x")->title == "Other X");
  EXPECT(!menu::FindEntry(built, "a", ""));
  EXPECT(!menu::FindEntry(built, "b", "y"));
}

void TheIconClosestAboveSixteenWins() {
  EXPECT(menu::PickIcon({{32, "big"}, {16, "small"}, {64, "huge"}}) == "small");
  EXPECT(menu::PickIcon({{32, "big"}, {64, "huge"}}) == "big");
  EXPECT(menu::PickIcon({{8, "tiny"}, {12, "less"}}) == "less");
  EXPECT(menu::PickIcon({}).empty());
}

void IconPathsResolveInsideTheExtensionOnly() {
  EXPECT(menu::ClassifyIcon("icons/a.svg", "abc").kind == IconKind::kResource);
  EXPECT(menu::ClassifyIcon("/icons/a.svg?x#y", "abc").value == "icons/a.svg");
  EXPECT(menu::ClassifyIcon("./a.png", "abc").value == "a.png");
  EXPECT(menu::ClassifyIcon("chrome-extension://abc/i/b.png", "abc").value == "i/b.png");
  EXPECT(menu::ClassifyIcon("chrome-extension://other/i/b.png", "abc").kind == IconKind::kNone);
  EXPECT(menu::ClassifyIcon("https://example.com/a.png", "abc").kind == IconKind::kNone);
  EXPECT(menu::ClassifyIcon("data:image/png;base64,AAAA", "abc").kind == IconKind::kData);
  EXPECT(menu::ClassifyIcon("data:text/html,hi", "abc").kind == IconKind::kNone);
  EXPECT(menu::ClassifyIcon("", "abc").kind == IconKind::kNone);
  EXPECT(menu::IconMimeType("a/B.SVG") == "image/svg+xml");
  EXPECT(menu::IconMimeType("a/b.png") == "image/png");
}

void ClicksParse() {
  const auto click = menu::ParseClick(2, {"Ctrl", "Shift"});
  EXPECT(click && click->button == 2 && click->ctrl && click->shift && !click->alt && !click->command);
  EXPECT(menu::ParseClick(std::nullopt, {})->button == 0);
  EXPECT(menu::ParseClick(1, {"MacCtrl", "Command", "Alt"})->ctrl);
  EXPECT(!menu::ParseClick(3, {}));
  EXPECT(!menu::ParseClick(0, {"Hyper"}));
}

}

int main() {
  OnlyTabItemsThatAreVisibleAppear();
  ASingleTopLevelItemStandsAloneWithTheExtensionIcon();
  SeveralTopLevelItemsGoUnderTheExtensionName();
  ExtensionsFollowInstallOrder();
  SeparatorsAreTrimmed();
  ChecksOnlyStickToCheckablesAndChildrenOnlyToNormalItems();
  TitlesKeepPercentS();
  FindEntrySkipsTheGroupAndMatchesTheExtension();
  TheIconClosestAboveSixteenWins();
  IconPathsResolveInsideTheExtensionOnly();
  ClicksParse();
  if (failures) return 1;
  std::cout << "ok\n";
  return 0;
}
