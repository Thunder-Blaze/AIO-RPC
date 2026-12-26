import { agent } from "./generic-media";
export default agent(
  "chatgpt.com",
  "chatgpt",
  "ChatGPT",
  '[data-testid="model-switcher-dropdown-button"]',
  '[data-testid="stop-button"]',
);
