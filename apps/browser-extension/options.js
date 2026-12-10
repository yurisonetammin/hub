const form = document.querySelector("form");
const endpoint = document.querySelector("#endpoint");
const token = document.querySelector("#token");
const target = document.querySelector("#target");
const output = document.querySelector("output");
const saved = await chrome.storage.local.get(["endpoint", "token", "target"]);
endpoint.value = saved.endpoint || endpoint.value;
token.value = saved.token || "";
target.value = saved.target === "workspace" ? "workspace" : "drawer";
endpoint.addEventListener("paste", (event) => {
  const [url, key] = event.clipboardData.getData("text/plain").trim().split(/\r?\n/);
  if (!/^http:\/\/127\.0\.0\.1:\d{1,5}\/capture$/.test(url) || !/^[0-9a-f]{64}$/i.test(key)) return;
  event.preventDefault();
  endpoint.value = url;
  token.value = key;
});
form.addEventListener("submit", async (event) => {
  event.preventDefault();
  if (!/^http:\/\/127\.0\.0\.1:\d{1,5}\/capture$/.test(endpoint.value.trim())) {
    output.value = "Enter the local Inspector endpoint from Agent HUD.";
    return;
  }
  await chrome.storage.local.set({ endpoint: endpoint.value.trim(), token: token.value.trim(), target: target.value });
  output.value = "Connection saved.";
});
