// Lets somebody who is in a call use the TURN server, which carries the call
// where the two devices cannot reach each other (Cloudflare Realtime). It is
// paid for by the gigabyte, so its key stays here: the app gets a password that
// ends by itself, and only for a call that is on.
//
// Secrets: TURN_KEY_ID and TURN_KEY_API_TOKEN, those of a TURN key. An SFU app
// has an id and a token too, which do not work here.

/** No call goes on for longer: the server cuts it off then. */
const SECONDS = 6 * 60 * 60;
const TIMEOUT = 4000;
/** One of a kind: each costs the devices a signal. By UDP, or where a network
 * lets only the web through. */
const WAYS = [":3478?transport=udp", ":80?transport=tcp", ":443?transport=tcp"];

/** Whether who asks is in this call, as the database sees it: a call between two
 * by its id, a place in the call of a group by its number. */
async function isIn(request: Request, call: unknown, seat: unknown): Promise<boolean> {
  const [token, key] = [request.headers.get("Authorization"), request.headers.get("apikey")];
  if (!token || !key) return false;
  const [name, body] = Number.isSafeInteger(seat)
    ? ["follow_group_call", { p_seat: seat, p_after: null }]
    // None of the signals: those are the app's to take.
    : ["follow_call", { p_id: call, p_after: Number.MAX_SAFE_INTEGER }];
  const answer = await fetch(`${Deno.env.get("SUPABASE_URL")}/rest/v1/rpc/${name}`, {
    method: "POST",
    headers: { Authorization: token, apikey: key, "Content-Type": "application/json" },
    body: JSON.stringify(body),
    signal: AbortSignal.timeout(TIMEOUT),
  });
  const said = await answer.json().catch(() => null);
  return answer.ok && typeof said?.state === "string" && said.state !== "ended";
}

interface Server {
  urls: string[] | string;
  username?: string;
  credential?: string;
}

/** The servers that carry a call, each in few ways. */
export function carriers(servers: Server[]): Server[] {
  return servers
    .filter((server) => server.username && server.credential)
    .map((server) => ({
      ...server,
      urls: [server.urls].flat().filter((url) => WAYS.some((way) => url.endsWith(way))),
    }))
    .filter((server) => server.urls.length > 0);
}

export async function handle(request: Request): Promise<Response> {
  const [id, token] = [Deno.env.get("TURN_KEY_ID"), Deno.env.get("TURN_KEY_API_TOKEN")];
  // Calls then go only from device to device.
  if (!id || !token) return Response.json({ servers: [] });
  const { call, seat } = await request.json().catch(() => ({}));
  try {
    if (!(await isIn(request, call, seat))) return Response.json({ code: "no_such_call" }, { status: 403 });
    const answer = await fetch(`https://rtc.live.cloudflare.com/v1/turn/keys/${id}/credentials/generate-ice-servers`, {
      method: "POST",
      headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
      body: JSON.stringify({ ttl: SECONDS }),
      signal: AbortSignal.timeout(TIMEOUT),
    });
    if (!answer.ok) throw new Error(`${answer.status} ${await answer.text()}`);
    return Response.json({ servers: carriers((await answer.json()).iceServers) });
  } catch (error) {
    console.error("turn:", error);
    return Response.json({ code: "no_server" }, { status: 502 });
  }
}

if (import.meta.main !== false) Deno.serve(handle);
