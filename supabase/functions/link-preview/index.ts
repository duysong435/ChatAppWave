// Says what a web page is about: the title and description it gives itself.
// The app asks here and not the site, which so learns nothing of its readers.
//
// Anybody may put any address in a message, so only public web servers are
// asked, little is read, and nothing but the page's own words is answered.

const LONGEST_URL = 2000;
const MOST_BYTES = 512 * 1024;
const MOST_REDIRECTS = 3;
const TIMEOUT = 6000;

class Refused extends Error {}

function v4(address: string): number[] | null {
  const parts = address.split(".").map(Number);
  return parts.length === 4 && parts.every((p) => Number.isInteger(p) && p >= 0 && p <= 255) ? parts : null;
}

/** Whether an address is on the public internet. */
export function isPublic(address: string): boolean {
  const parts = v4(address);
  if (parts) {
    const [a, b, c] = parts;
    return !(
      a === 0 || a === 10 || a === 127 || a >= 224 ||
      (a === 100 && b >= 64 && b <= 127) || (a === 169 && b === 254) ||
      (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168) ||
      (a === 192 && b === 0 && (c === 0 || c === 2)) || (a === 198 && (b === 18 || b === 19)) ||
      (a === 198 && b === 51 && c === 100) || (a === 203 && b === 0 && c === 113)
    );
  }
  // Global unicast, without the ranges that lead to an IPv4 address or are for
  // documentation.
  const text = address.toLowerCase();
  return /^[23][0-9a-f]{3}:/.test(text) && !/^(2001:0{0,3}:|2001::|2001:0?db8:|2002:)/.test(text);
}

/** The address to ask, if it is a public web server's. */
async function checked(address: string, base?: string): Promise<URL> {
  let url: URL;
  try {
    url = new URL(address, base);
  } catch {
    throw new Refused("not an address");
  }
  if (!["https:", "http:"].includes(url.protocol) || url.port || url.username || url.password) {
    throw new Refused("not a web address");
  }
  // Also what a number or "[::1]" stands for: the parser writes them out.
  const host = url.hostname.replace(/^\[|\]$/g, "");
  if (v4(host) || host.includes(":")) {
    if (!isPublic(host)) throw new Refused("not public");
    return url;
  }
  if (!host.includes(".") || /\.(local|internal|localhost|arpa)$/.test(host)) throw new Refused("not public");
  const found = await Promise.all([
    Deno.resolveDns(host, "A").catch(() => []),
    Deno.resolveDns(host, "AAAA").catch(() => []),
  ]);
  const addresses = found.flat();
  if (addresses.length === 0 || !addresses.every(isPublic)) throw new Refused("not public");
  return url;
}

/** The start of the page, or "" when it is not one. */
async function read(address: string, signal: AbortSignal): Promise<{ url: URL; html: string }> {
  let url = await checked(address);
  for (let hops = 0; ; hops++) {
    const response = await fetch(url, {
      redirect: "manual",
      signal,
      headers: { "User-Agent": "Mozilla/5.0 (compatible; LinkPreview/1.0)", Accept: "text/html" },
    });
    const next = response.headers.get("location");
    if (response.status >= 300 && response.status < 400 && next) {
      await response.body?.cancel();
      if (hops === MOST_REDIRECTS) throw new Refused("too many redirects");
      url = await checked(next, url.href);
      continue;
    }
    if (!response.ok || !response.body || !/^(text\/html|application\/xhtml)/i.test(response.headers.get("content-type") ?? "")) {
      await response.body?.cancel();
      return { url, html: "" };
    }
    const charset = /charset=["']?([\w-]+)/i.exec(response.headers.get("content-type") ?? "")?.[1] ?? "utf-8";
    let decoder: TextDecoder;
    try {
      decoder = new TextDecoder(charset);
    } catch {
      decoder = new TextDecoder();
    }
    const reader = response.body.getReader();
    let html = "";
    let bytes = 0;
    while (bytes < MOST_BYTES) {
      const { done, value } = await reader.read();
      if (done) break;
      bytes += value.length;
      html += decoder.decode(value, { stream: true });
      if (/<\/head>/i.test(html)) break;
    }
    await reader.cancel().catch(() => {});
    return { url, html };
  }
}

const ENTITIES: Record<string, string> = { amp: "&", lt: "<", gt: ">", quot: '"', apos: "'", nbsp: " " };

function plain(text: string, longest: number): string {
  const decoded = text.replace(/&(#x[0-9a-f]+|#\d+|\w+);/gi, (whole, name: string) => {
    if (!name.startsWith("#")) return ENTITIES[name.toLowerCase()] ?? whole;
    const code = /^#x/i.test(name) ? parseInt(name.slice(2), 16) : parseInt(name.slice(1), 10);
    return code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : "";
  });
  const line = decoded.replace(/[\s\p{Cc}]+/gu, " ").trim();
  const letters = [...line];
  return letters.length > longest ? `${letters.slice(0, longest - 1).join("")}…` : line;
}

/** What a page says of itself. */
export function about(html: string): { title: string; description: string } {
  const said: Record<string, string> = {};
  for (const [tag] of html.matchAll(/<meta\s[^>]{1,2000}>/gi)) {
    const attribute = (name: string) => {
      const found = new RegExp(`\\s${name}\\s*=\\s*(?:"([^"]*)"|'([^']*)')`, "i").exec(tag);
      return found?.[1] ?? found?.[2];
    };
    const name = (attribute("property") ?? attribute("name"))?.toLowerCase();
    const content = attribute("content");
    if (name && content) said[name] ??= content;
  }
  const title = said["og:title"] ?? said["twitter:title"] ?? /<title[^>]*>([^<]*)<\/title>/i.exec(html)?.[1] ?? "";
  const description = said["og:description"] ?? said["twitter:description"] ?? said["description"] ?? "";
  return { title: plain(title, 200), description: plain(description, 300) };
}

/** Whether the request is a signed-in user's. */
async function signedIn(request: Request): Promise<boolean> {
  const [token, key] = [request.headers.get("Authorization"), request.headers.get("apikey")];
  if (!token || !key) return false;
  const answer = await fetch(`${Deno.env.get("SUPABASE_URL")}/auth/v1/user`, {
    headers: { Authorization: token, apikey: key },
  });
  await answer.body?.cancel();
  return answer.ok;
}

export async function handle(request: Request): Promise<Response> {
  if (!(await signedIn(request))) return Response.json({ code: "not_signed_in" }, { status: 401 });
  const { url: address } = await request.json().catch(() => ({}));
  if (typeof address !== "string" || address.length > LONGEST_URL) {
    return Response.json({ code: "not_an_address" }, { status: 400 });
  }
  try {
    const { url, html } = await read(address, AbortSignal.timeout(TIMEOUT));
    return Response.json({ ...about(html), host: url.hostname.replace(/^www\./, "") });
  } catch (error) {
    if (error instanceof Refused) return Response.json({ code: "refused" }, { status: 400 });
    // The site's fault: the app must not ask again and again.
    return Response.json({ title: "", description: "", host: "" });
  }
}

if (import.meta.main !== false) Deno.serve(handle);
