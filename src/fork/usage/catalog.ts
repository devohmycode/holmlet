import { invoke } from "@tauri-apps/api/core";
import { createStore } from "../../lib/store";
import { isNative } from "../../platform/native";
import type { PriceCatalog } from "./prices";

export const priceCatalog = createStore<PriceCatalog | undefined>(undefined);
let nextCheck = 0;
let loading = false;

// Reuse the token viewer's poll. Rust shares the persistent cache and request across windows.
export async function refreshPrices() {
  if (!isNative || loading || Date.now() < nextCheck) return;
  loading = true;
  try {
    const data = await invoke<PriceCatalog>("usage_prices");
    if (data.updatedAt) priceCatalog.set(data);
    nextCheck = Math.max(data.updatedAt + 86_400_000, Date.now() + 60_000);
  } catch {
    // Embedded prices and the last working catalog remain usable.
    nextCheck = Date.now() + 3_600_000;
  } finally {
    loading = false;
  }
}
