const OPEN = { type: "lacuna-open" };

chrome.commands.onCommand.addListener(async (command, tab) => {
  if (command !== "open-note") return;
  try {
    await chrome.tabs.sendMessage(tab.id, OPEN);
    return;
  } catch {
    // The tab has no content script yet. Inject it below.
  }
  try {
    await chrome.scripting.executeScript({
      target: { tabId: tab.id },
      files: ["colors.js", "content.js"],
    });
    await chrome.tabs.sendMessage(tab.id, OPEN);
  } catch {
    // Chrome blocks injection on this page (chrome://, Web Store, PDF viewer).
    chrome.action.openPopup();
  }
});
