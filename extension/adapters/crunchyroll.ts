import { streaming } from "./streaming";
export default streaming(
  "crunchyroll.com",
  "crunchyroll",
  "anime",
  "[data-t='series-title'],.show-title-link,main a[href*='/series/']",
  "h1",
);
