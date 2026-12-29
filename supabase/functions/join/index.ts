// Where a group's invite link leads: from a browser on to the app, which asks
// the database about the link. Nothing is known or told here. A page of its own
// is not possible: Supabase serves functions' HTML as plain text.

const PACKAGE = "com.chatwave.app";

/** What a code looks like: 16 random bytes in base64url. */
export function leadsTo(address: string, agent: string): string | null {
  const code = new URL(address).searchParams.get("c") ?? "";
  if (!/^[A-Za-z0-9_-]{22}$/.test(code)) return null;
  // Browsers on Android open apps by an address of this form alone.
  return /android/i.test(agent)
    ? `intent://join/${code}#Intent;scheme=chatwave;package=${PACKAGE};end`
    : `chatwave://join/${code}`;
}

Deno.serve((request: Request) => {
  const headers: Record<string, string> = {
    "content-type": "text/plain; charset=utf-8",
    "cache-control": "no-store",
    "referrer-policy": "no-referrer",
  };
  if (request.method !== "GET" && request.method !== "HEAD") return new Response(null, { status: 405, headers });
  const target = leadsTo(request.url, request.headers.get("user-agent") ?? "");
  if (!target) return new Response("Link mời không đúng.", { status: 400, headers });
  return new Response("Mở link này trên điện thoại đã cài ChatWave để vào nhóm.", {
    status: 302,
    headers: { ...headers, location: target },
  });
});
