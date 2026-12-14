import { askNotch } from "../../lib/tauriTransport";
import { isNotchWindow } from "../../lib/windowKind";
import { useEffect } from "react";
import { createStore } from "../../lib/store";
import { refreshPrices } from "../../fork/usage/catalog";
import { rowVisible } from "../../notch/row/visibility";
import { fetchUsage, fetchUsageTokens } from "../../platform/services";
import { createQuotaPoller, type UsageState } from "../../fork/usage/polling";
import { settings } from "../../settings/store";
import { onBarShows } from "../taskbar/barPanels";
import { shownIds } from "./cards";
import type { TokenReport } from "./tokens";

// Local log scanning has its own cadence, only while token counts are on screen.
const POLL_MS = 60_000;

export const usage = createStore<UsageState>({ providers: [], loading: false, updatedAt: null });
const viewers = createStore(0);
const quotaPoller = createQuotaPoller(fetchUsage, usage.set);

export function refreshUsage(): Promise<void> {
  if (!isNotchWindow) {
    askNotch({ kind: "refresh", what: "usage" });
    return Promise.resolve();
  }
  return quotaPoller.refresh();
}

function apply() {
  const s = settings.get();
  const shown = (s.closed.parts.rings && rowVisible.get()) || viewers.get() > 0;
  quotaPoller.configure(shownIds(s.aiUsage.order, s.usage), shown, s.aiUsage.claudeIntervalSecs);
}

export function startUsagePolling() {
  apply();
  settings.subscribe(apply);
  rowVisible.subscribe(apply);
  viewers.subscribe(apply);
  // A bar's panel showing AI usage counts as one more open view, so the notch fetches for it.
  onBarShows("usage", (shown) => viewers.set((n) => n + (shown ? 1 : -1)));
}

/** For views that show the quotas: polling while mounted. */
export function useUsageViewer() {
  useEffect(() => {
    viewers.set((n) => n + 1);
    return () => viewers.set((n) => n - 1);
  }, []);
}

/** Tokens from the local logs. Read only while the AI usage tool is open; Rust reads just the lines added since the last time. */
export const tokens = createStore<{ report: TokenReport | null; readAt: number | null; loading: boolean; failed: boolean }>({ report: null, readAt: null, loading: false, failed: false });

let tokenViewers = 0;
let tokenTimer: ReturnType<typeof setInterval> | null = null;

export function refreshTokens() {
  if (tokens.get().loading) return;
  void refreshPrices();
  tokens.set((s) => ({ ...s, loading: true }));
  fetchUsageTokens().then(
    (report) => tokens.set({ report, readAt: Date.now(), loading: false, failed: false }),
    () => tokens.set((s) => ({ ...s, loading: false, failed: true })),
  );
}

/** `active` false (no card shows tokens and the models page is closed): no reading at all. */
export function useTokens(active: boolean) {
  useEffect(() => {
    if (!active) return;
    if (tokenViewers++ === 0) {
      refreshTokens();
      tokenTimer = setInterval(refreshTokens, POLL_MS);
    }
    return () => {
      if (--tokenViewers === 0 && tokenTimer) {
        clearInterval(tokenTimer);
        tokenTimer = null;
      }
    };
  }, [active]);
  return tokens.use();
}
