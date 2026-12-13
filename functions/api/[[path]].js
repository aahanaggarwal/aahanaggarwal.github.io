// Proxies public /api/* requests on aahan.dev to the callybox Cloudflare Tunnel,
// with short Cloudflare edge caching on read-only endpoints to cut TTFB and tunnel load.
const EDGE_CACHE_TTLS = [
  { prefix: "/api/vitals", ttl: 5 },
  { prefix: "/api/tidbyt/", ttl: 4 },
  { prefix: "/api/guestbook", ttl: 10 },
];

function cacheTtlFor(method, pathname) {
  if (method !== "GET" && method !== "HEAD") return 0;
  for (const rule of EDGE_CACHE_TTLS) {
    if (pathname === rule.prefix || pathname.startsWith(rule.prefix)) {
      return rule.ttl;
    }
  }
  return 0;
}

export async function onRequest(context) {
  const origin = context.env.CALLYBOX_ORIGIN || "https://box.aahan.dev";
  const incomingUrl = new URL(context.request.url);
  const method = context.request.method;
  const ttl = cacheTtlFor(method, incomingUrl.pathname);

  const cache = ttl > 0 ? caches.default : null;
  const cacheKey = cache
    ? new Request(`${incomingUrl.origin}${incomingUrl.pathname}`, { method: "GET" })
    : null;

  if (cache && cacheKey) {
    const hit = await cache.match(cacheKey);
    if (hit) return hit;
  }

  const targetUrl = new URL(incomingUrl.pathname + incomingUrl.search, origin);
  const headers = new Headers(context.request.headers);
  headers.delete("host");
  const clientIp = context.request.headers.get("cf-connecting-ip");
  if (clientIp) headers.set("cf-connecting-ip", clientIp);

  try {
    const resp = await fetch(targetUrl.toString(), {
      method,
      headers,
      body: ["GET", "HEAD"].includes(method) ? undefined : context.request.body,
      redirect: "manual",
    });

    if (cache && cacheKey && resp.ok) {
      const cachedHeaders = new Headers(resp.headers);
      cachedHeaders.set("Cache-Control", `public, max-age=${ttl}, s-maxage=${ttl}`);
      const out = new Response(resp.body, { status: resp.status, headers: cachedHeaders });
      context.waitUntil(cache.put(cacheKey, out.clone()));
      return out;
    }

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
