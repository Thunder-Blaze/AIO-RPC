import { agent } from "./generic-media";
export default agent(
  "claude.ai",
  "claude",
  "Claude",
  'button[data-testid="model-selector-dropdown"]',
  'button[aria-label*="Stop"]',
);
