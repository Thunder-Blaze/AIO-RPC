// Generated from Rust by bun scripts/types.ts

export type Category = "game" | "video" | "anime" | "ai_agent" | "editor" | "music" | "browser";
export type ActivityType = "playing" | "listening" | "watching" | "competing";

export interface PresenceConfig {
  allowed_providers?: string[];
  client_id?: string | null;
  client_ids?: {
    ai_agent?: string;
    anime?: string;
    browser?: string;
    editor?: string;
    game?: string;
    music?: string;
    video?: string;
  };
  domains?: {
    [k: string]: Category;
  };
  games?: {
    [k: string]: Game;
  };
  ignored_providers?: string[];
  mode?: "single" | "multi";
  paused?: boolean;
  priority?: Category[];
  privacy?: Privacy;
  providers?: {
    [k: string]: ProviderConfig;
  };
  sources?: Sources;
}
export interface Game {
  artwork_url?: string | null;
  defer_to_discord?: boolean;
  name: string;
  steam_id?: number | null;
}
export interface Privacy {
  hide_chat_titles?: boolean;
  hide_filenames?: boolean;
  hide_private_repos?: boolean;
  ignored_apps?: string[];
  ignored_domains?: string[];
  ignored_repos?: string[];
  private_repos?: string[];
}
export interface ProviderConfig {
  activity_type?: ActivityType | null;
  client_id?: string | null;
  enabled?: boolean;
  icon_url?: string | null;
  idle_timeout_secs?: number;
  name?: string | null;
  pause_timeout_secs?: number;
  status_display_type?: number;
  title_cleaner?: string | null;
}
export interface Sources {
  desktop?: boolean;
  games?: boolean;
  media?: boolean;
  metadata?: boolean;
  mpv?: boolean;
  mpv_socket?: string | null;
}
