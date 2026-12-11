import { api, type LiveSlot } from "./api";

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

/** The shared clock: the local clock corrected by the measured skew, in unix seconds. */
export const sharedNow = (skew: number) => Date.now() / 1000 + skew;

/** `1:58:07` or `58:07`. */
export function clock(seconds: number) {
  const s = Math.max(0, Math.floor(seconds));
  const hours = Math.floor(s / 3600);
  const minutes = Math.floor(s / 60) % 60;
  const tail = String(s % 60).padStart(2, "0");
  return hours ? `${hours}:${String(minutes).padStart(2, "0")}:${tail}` : `${minutes}:${tail}`;
}

/**
 * Starts whatever is on air, at the position the schedule says it has reached.
 * If a movie has just ended, this waits out the gap until the next one starts.
 */
export async function joinLive(): Promise<LiveSlot> {
  const { source, slot, skew_secs } = await api.livePrepare();
  let now = sharedNow(skew_secs);
  if (now < slot.start) {
    await sleep((slot.start - now) * 1000);
    now = sharedNow(skew_secs);
  }
  await api.play({
    source,
    title: slot.movie.title,
    subtitle_url: null,
    details: null,
    season: 0,
    episode: 0,
    stream_filename: null,
    start_seconds: Math.max(0, Math.floor(now - slot.start)),
    live: { start: slot.start, skew: skew_secs },
  });
  return slot;
}
