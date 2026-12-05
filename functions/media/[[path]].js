// Serves optimized photos and album index from the aahan-pics R2 bucket with
// Cloudflare edge caching to keep R2 Class B reads near zero.
export async function onRequestGet(context) {
  const bucket = context.env.PICS_BUCKET;
  if (!bucket) {
    return new Response("Media bucket not bound", { status: 503 });
  }

  const parts = context.params.path || [];
  const key = Array.isArray(parts) ? parts.join("/") : String(parts);
  if (
    !key ||
    key.includes("..") ||
    !(key === "index.json" || key.startsWith("thumbs/") || key.startsWith("full/"))
  ) {
    return new Response("Not found", { status: 404 });
  }

  const cache = caches.default;
  const cacheKey = new Request(context.request.url, { method: "GET" });
  const cached = await cache.match(cacheKey);
  if (cached) return cached;

  const object = await bucket.get(key);
  if (!object) {
    return new Response("Not found", { status: 404 });
  }

  const isManifest = key === "index.json";
  const contentType = isManifest
    ? "application/json; charset=utf-8"
    : key.endsWith(".jpg") || key.endsWith(".jpeg")
      ? "image/jpeg"
      : "image/webp";

  const headers = new Headers();
  headers.set("Content-Type", contentType);
  headers.set(
    "Cache-Control",
    isManifest
      ? "public, max-age=60"
      : "public, max-age=31536000, immutable"
  );
  headers.set("X-Content-Type-Options", "nosniff");
  if (object.httpEtag) headers.set("ETag", object.httpEtag);

  const response = new Response(object.body, { status: 200, headers });
  context.waitUntil(cache.put(cacheKey, response.clone()));
  return response;
}
