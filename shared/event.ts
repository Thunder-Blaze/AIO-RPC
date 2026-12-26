// Generated from Rust by bun scripts/types.ts

export type Event = ActivityEvent | Stop;
export type ActivityType = "playing" | "listening" | "watching" | "competing";
export type Category = "game" | "video" | "anime" | "ai_agent" | "editor" | "music" | "browser";
export type Phase =
  "planning" | "editing" | "running_tools" | "testing" | "thinking" | "generating" | "waiting" | "idle";

export interface ActivityEvent {
  activity_type?: ActivityType | null;
  album?: string | null;
  app?: string | null;
  artwork_url?: string | null;
  branch?: string | null;
  browser?: string | null;
  /**
   * @maxItems 2
   */
  buttons?: [] | [Button] | [Button, Button];
  category: Category;
  column?: number | null;
  diagnostics?: number | null;
  duration_secs?: number | null;
  episode?: number | null;
  extra?: {
    [k: string]: string;
  } | null;
  filename?: string | null;
  is_live?: boolean;
  is_playing?: boolean;
  language?: string | null;
  large_url?: string | null;
  line?: number | null;
  model?: string | null;
  phase?: Phase | null;
  playback_rate?: number;
  position_secs?: number | null;
  private_repo?: boolean;
  project?: string | null;
  provider: string;
  season?: number | null;
  site?: string | null;
  small_image?: string | null;
  small_text?: string | null;
  small_url?: string | null;
  source_id: string;
  state_url?: string | null;
  steam_id?: number | null;
  subtitle?: string | null;
  /**
   * Required except for editor and ai_agent events.
   */
  title?: string | null;
  ttl_secs?: number;
  url?: string | null;
  year?: number | null;
}
export interface Button {
  label: string;
  url: string;
}
export interface Stop {
  source_id: string;
  stop: true;
}
