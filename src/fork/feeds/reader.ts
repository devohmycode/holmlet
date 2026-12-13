/** Links from article HTML and attachments must never navigate the frame or the notch. */
export function webLink(value?: string | null): boolean {
  if (!value) return false;
  try {
    const url = new URL(value);
    return url.protocol === "https:" || url.protocol === "http:";
  } catch {
    return false;
  }
}

/** The sandbox also forbids scripts. Keep the policy before any article markup. */
export function articleDocument(html: string, remote: boolean): string {
  const policy = `default-src 'none'; script-src 'none'; style-src 'unsafe-inline'; img-src data:${remote ? " https:" : ""}; base-uri 'none'; form-action 'none'`;
  return `<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${policy}">
<meta name="referrer" content="no-referrer"><style>
body { margin: 0 8px 12px; font: 14px/1.6 system-ui, sans-serif; overflow-wrap: anywhere; }
body > :first-child { margin-top: 0; }
h1,h2,h3 { font-size: 1.15em; line-height: 1.35; }
img,video,table { max-width: 100%; height: auto; }
a[role=link] { color: var(--link); cursor: pointer; text-decoration: underline; }
blockquote { border-inline-start: 3px solid var(--link); margin-inline: 0; padding-inline-start: 12px; }
pre { white-space: pre-wrap; }
</style></head><body dir="auto">${html}</body></html>`;
}
