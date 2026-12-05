import { checkSameOrigin } from "./_auth.js";

// Proxies /private/* to callybox aahan-box, enforcing CSRF Origin check on
// mutations and attaching the shared origin secret. Auth & login happen natively
// in aahan-box using Argon2id + signed HttpOnly cookies.
export async function onRequest(context) {
  if (!checkSameOrigin(context.request)) {
    return new Response("Forbidden: cross-origin request blocked.", {
      status: 403,
      headers: { "Cache-Control": "no-store" },
    });
  }

  const origin = context.env.CALLYBOX_ORIGIN || "https://box.aahan.dev";
  const secret = context.env.CALLYBOX_ORIGIN_SECRET;
  if (!secret) {
    return new Response("Private bridge not configured yet", {
      status: 503,
      headers: { "Cache-Control": "no-store" },
    });
  }

  const incomingUrl = new URL(context.request.url);
  const targetUrl = new URL(incomingUrl.pathname + incomingUrl.search, origin);

  const headers = new Headers(context.request.headers);
  headers.delete("host");
  headers.set("x-aahan-origin-secret", secret);
  const clientIp = context.request.headers.get("cf-connecting-ip");
  if (clientIp) headers.set("cf-connecting-ip", clientIp);

  try {
    return await fetch(targetUrl.toString(), {
      method: context.request.method,
      headers,
      body: ["GET", "HEAD"].includes(context.request.method) ? undefined : context.request.body,
      redirect: "manual",
    });
  } catch {
    return new Response("Callybox is currently offline.", {
      status: 503,
      headers: { "Cache-Control": "no-store" },
    });
  }
}
