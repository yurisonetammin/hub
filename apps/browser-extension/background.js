const inProgress = new Set();

chrome.action.onClicked.addListener(async (tab) => {
  const {endpoint, token} = await chrome.storage.local.get(["endpoint", "token"]);
  if (!endpoint || !token) {
    await chrome.runtime.openOptionsPage();
    return;
  }
  if (inProgress.has(tab.id)) return;
  inProgress.add(tab.id);
  try {
    const [{result}] = await chrome.scripting.executeScript({target: {tabId: tab.id}, files: ["pick.js"]});
    if (!result) return;
    let image;
    const [active] = await chrome.tabs.query({active: true, windowId: tab.windowId});
    if (active?.id !== tab.id || active.url !== tab.url) {
      throw new Error("Keep the captured tab active until the draft opens.");
    }
    try {
      const screenshot = await chrome.tabs.captureVisibleTab(tab.windowId, {format: "png"});
      const [stillActive] = await chrome.tabs.query({active: true, windowId: tab.windowId});
      if (stillActive?.id === tab.id && stillActive.url === tab.url) {
        image = await cropScreenshot(screenshot, result);
      }
    } catch {
      // Page context can still be reviewed when the browser refuses a screenshot.
    }
    const response = await fetch(endpoint, {
      method: "POST",
      headers: {"Authorization": `Bearer ${token}`, "Content-Type": "application/json"},
      body: JSON.stringify({text: result.text, image, target: result.target === "workspace" ? "workspace" : "drawer"}),
    });
    if (!response.ok) throw new Error(await response.text() || `Inspector returned ${response.status}`);
    await showResult(tab.id, "OK", "Agent HUD draft opened");
  } catch (error) {
    await showResult(tab.id, "!", String(error));
  } finally {
    inProgress.delete(tab.id);
  }
});

async function showResult(tabId, badge, title) {
  await chrome.action.setBadgeText({tabId, text: badge});
  await chrome.action.setTitle({tabId, title});
}

async function cropScreenshot(url, {rect, viewport, strokes}) {
  const bitmap = await createImageBitmap(await (await fetch(url)).blob());
  const sx = bitmap.width / viewport.width;
  const sy = bitmap.height / viewport.height;
  const width = Math.max(1, Math.min(bitmap.width, Math.floor(rect.width * sx)));
  const height = Math.max(1, Math.min(bitmap.height, Math.floor(rect.height * sy)));
  const scale = Math.min(1, 1536 / Math.max(width, height));
  const canvas = new OffscreenCanvas(
    Math.max(1, Math.round(width * scale)),
    Math.max(1, Math.round(height * scale)),
  );
  const context = canvas.getContext("2d");
  context.drawImage(bitmap, rect.x * sx, rect.y * sy, width, height, 0, 0, canvas.width, canvas.height);
  bitmap.close();
  context.strokeStyle = "#ff3d72";
  context.lineWidth = 3 * sx * scale;
  context.lineCap = "round";
  context.lineJoin = "round";
  for (const stroke of strokes) {
    context.beginPath();
    for (const [i, point] of stroke.entries()) {
      const x = (point.x - rect.x) * sx * scale;
      const y = (point.y - rect.y) * sy * scale;
      if (i === 0) context.moveTo(x, y);
      else context.lineTo(x, y);
    }
    context.stroke();
  }
  const blob = await canvas.convertToBlob({type: "image/png"});
  if (blob.size > 4 * 1024 * 1024) return undefined;
  const bytes = new Uint8Array(await blob.arrayBuffer());
  let binary = "";
  for (let i = 0; i < bytes.length; i += 8192) {
    binary += String.fromCharCode(...bytes.subarray(i, i + 8192));
  }
  return btoa(binary);
}
