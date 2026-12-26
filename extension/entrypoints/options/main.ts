import { browser } from "wxt/browser";
const input = document.querySelector("textarea")!;
const status = document.querySelector("span")!;
void browser.storage.local.get("domains").then(({ domains }) => {
  if (Array.isArray(domains)) input.value = domains.join("\n");
});
document.querySelector("button")!.onclick = async () => {
  const domains = input.value
    .split(/\s+/)
    .map((s) => s.trim().toLowerCase())
    .filter(Boolean);
  if (domains.some((d) => !/^[a-z0-9-]+(\.[a-z0-9-]+)*$/.test(d))) {
    status.textContent = "Enter hostnames without paths or protocols.";
    return;
  }
  await browser.storage.local.set({ domains });
  status.textContent = "Saved";
};
