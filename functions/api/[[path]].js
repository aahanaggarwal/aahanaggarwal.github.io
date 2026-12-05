// Proxies public /api/* requests on aahan.dev to the callybox Cloudflare Tunnel.
export async function onRequest(context) {
  const origin = context.env.CALLYBOX_ORIGIN || "https://box.aahan.dev";
  const incomingUrl = new URL(context.request.url);
  const targetUrl = new URL(incomingUrl.pathname + incomingUrl.search, origin);

  const headers = new Headers(context.request.headers);
  headers.delete("host");
  const clientIp = context.request.headers.get("cf-connecting-ip");
  if (clientIp) headers.set("cf-connecting-ip", clientIp);

  try {
    const resp = await fetch(targetUrl.toString(), {
      method: context.request.method,
      headers,
      body: ["GET", "HEAD"].includes(context.request.method) ? undefined : context.request.body,
      redirect: "manual",
    });
    return resp;
  } catch {
    return new Response(JSON.stringify({ ok: false, error: "callybox offline" }), {
      status: 503,
      headers: {
        "Content-Type": "application/json; charset=utf-8",
        "Cache-Control": "no-store",
      },
    });
  }
}
