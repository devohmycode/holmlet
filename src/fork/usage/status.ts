// Keep the stored identifiers intact so "Pro" from the API remains distinct from the label for "prolite".
export function planLabel(provider: string, plan: string): string {
  if (provider !== "codex") return plan;
  switch (plan.toLowerCase()) {
    case "prolite": return "Pro";
    case "pro": return "Pro (More)";
    case "promax": return "Pro (Max)";
    case "plus": return "Plus";
    default: return plan;
  }
}

// Round up until the deadline. After it passes, the next poll may still be in flight.
export function retryMinutes(retryAt: number | null | undefined, now: number): number | null {
  if (!retryAt || retryAt <= now) return null;
  const remaining = retryAt - now;
  return remaining < 60_000 ? 0 : Math.ceil(remaining / 60_000);
}

export function readingAge(now: number, readAt: number): number {
  return Math.max(0, now - readAt);
}
