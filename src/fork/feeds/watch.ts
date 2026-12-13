import { feeds } from "./service";

// Each window reads its own snapshot. Discard out-of-order replies and work completed after unmount.
export function watchFeeds<T>(load: () => Promise<T>, apply: (value: T) => void) {
  let version = 0;
  const refresh = () => {
    const current = ++version;
    void load().then((value) => { if (current === version) apply(value); }).catch(() => {});
  };
  const stop = feeds.onUpdated(refresh);
  const channel = typeof BroadcastChannel === "undefined" ? null : new BroadcastChannel("holmlet-feeds-changed");
  if (channel) channel.onmessage = refresh;
  refresh();
  return () => { version++; stop(); channel?.close(); };
}
