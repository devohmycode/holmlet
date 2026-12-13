// What the reader says about a feed that could not be found or fetched, from the short codes Rust gives (fetch.rs, discover.rs):
// the German text, which t() translates. A site that refuses or slows the reader down is told apart from an address without a feed.

const TEXTS: Record<string, string> = {
  offline: "Offline",
  busy: "Die Website bremst gerade die Abrufe. Später erneut versuchen.",
  denied: "Die Website verweigert den Zugriff.",
  "too-large": "Der Feed ist zu groß.",
};

export function errorKey(code: string): string {
  return TEXTS[code] ?? "Kein Feed unter dieser Adresse.";
}
