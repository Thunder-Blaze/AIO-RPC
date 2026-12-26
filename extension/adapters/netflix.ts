import { streaming } from "./streaming";
export default streaming(
  "netflix.com",
  "netflix",
  "video",
  '[data-uia="video-title"] h4,[data-uia="video-title"] h1',
  '[data-uia="video-title"] span',
);
