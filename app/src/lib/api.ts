import { convertFileSrc, invoke } from "@tauri-apps/api/core";

export type Provider = "moviebox" | "fourkhdhub" | "dramachi" | "bdix_circleftp" | "bdix_dhakaflix" | "addons" | "youtube";

export interface MediaId { provider: Provider; value: string }
export interface CatalogItem {
  id: MediaId;
  title: string;
  media_type: "movie" | "series";
  year: string | null;
  poster_url: string | null;
}
export interface Episode { season: number; number: number; title: string | null }
export interface Details extends CatalogItem {
  description: string | null;
  imdb_rating: string | number | null;
  director: string | null;
  stars: string | null;
  duration: string | null;
  genres: string[];
  seasons: { number: number; episodes: Episode[] }[];
  dubs: { subject_id: string; language: string; label: string }[];
}
export interface Release {
  provider: Provider;
  filename: string;
  quality: string | null;
  codec: string | null;
  language: string | null;
  size_bytes: number | null;
}
export interface Source {
  provider: Provider;
  url: string;
  headers: [string, string][];
  subtitle: string | null;
  source_label: string;
  max_height: number | null;
}
export interface Subtitle { name: string; url: string }
export interface HistoryItem {
  provider: Provider;
  subject_id: string;
  title: string;
  cover_url: string | null;
  season: number;
  episode: number;
  progress_seconds: number;
  duration_seconds: number | null;
  completed: boolean;
}
export interface Favorite { provider: Provider; subject_id: string; title: string; cover_url: string | null }
export interface Download {
  id: number;
  name: string;
  path: string;
  state: "queued" | "running" | "paused" | "completed" | "failed";
  percent: number;
  status: string;
}
export interface Addon { manifest_url: string; name: string; version: string | null; enabled: boolean }
export interface Channel { id: string; name: string; group: string; stream_url: string }
export interface Metrics {
  trending: number | null;
  rating: number | null;
  recent_rating: number | null;
  popularity: number | null;
}
export type Config = Record<string, unknown> & { download_dir: string | null };

export interface PartyTitle { provider: Provider; id: string; season: number; episode: number; title: string }
export interface Party {
  connected: boolean;
  encrypted: boolean;
  room: string;
  name: string;
  members: { name: string; title: PartyTitle | null; duration: number }[];
  title: PartyTitle | null;
  synced: boolean;
  error: string | null;
  left: boolean;
}

export interface PoolMovie {
  provider: Provider;
  id: string;
  title: string;
  year: number | null;
  runtime_secs: number;
  poster_url: string | null;
}
/** One scheduled showing. Times are unix seconds on the shared clock. */
export interface LiveSlot { movie: PoolMovie; start: number; end: number }
export interface LiveSchedule { now: number; skew_secs: number; from_cache: boolean; slots: LiveSlot[] }
export interface LiveStream { source: Source; slot: LiveSlot; skew_secs: number }

/** What the details page needs to open a title. */
export interface Target { provider: Provider; id: string; season?: number; episode?: number; autoplay?: boolean }

/** `width` is the most the image will be shown at, in device pixels. */
export const poster = (url: string, width = 400) => `${convertFileSrc(url, "poster")}?w=${width}`;

/** MovieBox home feeds. */
export const feeds = { all: "0", movie: "2", series: "19" };

export const api = {
  providers: () => invoke<{ id: Provider; label: string }[]>("providers"),
  search: (provider: Provider, query: string, page = 1) => invoke<CatalogItem[]>("search", { provider, query, page }),
  suggest: (query: string) => invoke<string[]>("suggest", { query }),
  homepage: (tab: string, page: number) =>
    invoke<{ items: CatalogItem[]; metrics: Record<string, Metrics> }>("homepage", { tab, page }),
  details: (provider: Provider, id: string) => invoke<Details>("details", { provider, id }),
  streams: (args: {
    provider: Provider;
    subjectId: string;
    season: number;
    episode: number;
    isSeries: boolean;
    forceRefresh: boolean;
  }) => invoke<{ releases: Release[]; blocked_addons: string[] }>("episode_streams", args),
  prepare: (args: {
    release: Release;
    siblings: Release[];
    subjectId: string;
    siblingIds: string[];
    season: number;
    episode: number;
  }) => invoke<{ source: Source; subtitles: Subtitle[] }>("prepare_playback", args),
  play: (request: {
    source: Source;
    title: string;
    subtitle_url: string | null;
    details: Details | null;
    season: number;
    episode: number;
    stream_filename: string | null;
    start_seconds?: number | null;
    live?: { start: number; skew: number } | null;
  }) => invoke<void>("play", { request }),
  control: (action: string, value?: number) => invoke<void>("player_control", { action, value }),
  download: (args: {
    release: Release;
    title: string;
    is_series: boolean;
    season: number;
    episode: number;
    subtitle_url: string | null;
    subtitle_language: string | null;
  }) => invoke<number>("download_start", { args }),
  downloads: () => invoke<Download[]>("downloads_list"),
  downloadControl: (id: number, action: "pause" | "resume" | "remove") =>
    invoke<void>("download_control", { id, action }),
  history: () => invoke<HistoryItem[]>("history_list"),
  removeHistory: (item: HistoryItem) => invoke<void>("history_remove", { item }),
  favorites: () => invoke<Favorite[]>("favorites_list"),
  toggleFavorite: (provider: Provider, details: Details) =>
    invoke<boolean>("favorite_toggle", { provider, details }),
  config: () => invoke<Config>("config_get"),
  saveConfig: (config: Config) => invoke<void>("config_set", { config }),
  addons: () => invoke<Addon[]>("addons_list"),
  installAddon: (url: string) => invoke<Addon[]>("addon_install", { url }),
  updateAddon: (url: string, remove: boolean) => invoke<Addon[]>("addon_update", { url, remove }),
  playlists: () => invoke<string[]>("tv_playlists_get"),
  savePlaylists: (playlists: string[]) => invoke<void>("tv_playlists_set", { playlists }),
  channels: () => invoke<{ channels: Channel[]; failed: number }>("tv_channels"),
  partyStatus: () => invoke<Party>("party_status"),
  partyJoin: (server: string, room: string, name: string) => invoke<void>("party_join", { server, room, name }),
  partyLeave: () => invoke<void>("party_leave"),
  liveSchedule: (count: number) => invoke<LiveSchedule>("live_movies_schedule", { count }),
  livePrepare: () => invoke<LiveStream>("live_movies_prepare"),
};
