chrome.runtime.onInstalled.addListener(() => {
  for (const [id, type, checked] of [
    ["Toggle", "checkbox", false],
    ["First", "radio", true],
    ["Second", "radio", false],
  ]) {
    chrome.contextMenus.create({ id, type, checked, title: id, contexts: ["action"] });
  }
  chrome.contextMenus.create({ id: "status", title: "Ready", contexts: ["action"] });
  chrome.contextMenus.create({ id: "page", title: "Page only", contexts: ["page"] });
});

chrome.contextMenus.onClicked.addListener(({ menuItemId, wasChecked, checked }, tab) => {
  chrome.contextMenus.update("status", { title: [menuItemId, tab.id, wasChecked, checked].join(" ") });
});
