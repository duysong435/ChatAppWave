// Where the link to a group (?c=) or to a person (?u=) leads: from a browser on
// to the app, which asks the database about it. Nothing is known or told here. A page of its own
// is not possible: Supabase serves functions' HTML as plain text.

const PACKAGE = "com.chatwave.app";

/** A code is 16 random bytes in base64url; a person is named by their username. */
export function leadsTo(address: string, agent: string): string | null {
  const { searchParams } = new URL(address);
  const [code, user] = [searchParams.get("c") ?? "", searchParams.get("u") ?? ""];
  const place = /^[A-Za-z0-9_-]{22}$/.test(code) ? `join/${code}` : /^[a-z0-9_]{3,20}$/.test(user) ? `user/${user}` : null;
  if (!place) return null;
  // Browsers on Android open apps by an address of this form alone.
  return /android/i.test(agent)
    ? `intent://${place}#Intent;scheme=chatwave;package=${PACKAGE};end`
    : `chatwave://${place}`;
}

Deno.serve((request: Request) => {
  const headers: Record<string, string> = {
    "content-type": "text/plain; charset=utf-8",
    "cache-control": "no-store",
    "referrer-policy": "no-referrer",
  };
  if (request.method !== "GET" && request.method !== "HEAD") return new Response(null, { status: 405, headers });
  const target = leadsTo(request.url, request.headers.get("user-agent") ?? "");
  if (!target) return new Response("Link không đúng.", { status: 400, headers });
  return new Response("Mở link này trên điện thoại đã cài Wave.", {
    status: 302,
    headers: { ...headers, location: target },
  });
});
