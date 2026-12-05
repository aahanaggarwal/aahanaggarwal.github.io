import { checkSameOrigin, verifyNativeSession } from "../../_auth.js";

// Handles authenticated photo uploads from /private/:
// 1. Verifies native HMAC-SHA256 HttpOnly session cookie + Owner role + CSRF Origin.
// 2. Enforces strict free-tier hard cap (5 GB max = 50% of R2's 10 GB free tier).
// 3. Delegates image decoding, EXIF stripping & Q85 JPEG encoding to callybox Rust server.
// 4. Stores thumb + full JPEG + updated index.json directly in R2 via Pages binding.

const MAX_BUCKET_BYTES = 5 * 1024 * 1024 * 1024;
const MAX_FILE_BYTES = 25 * 1024 * 1024;
const MAX_FILES_PER_BATCH = 20;

function jsonResp(data, status = 200) {
  return new Response(JSON.stringify(data), {
    status,
    headers: {
      "Content-Type": "application/json; charset=utf-8",
      "Cache-Control": "no-store",
    },
  });
}

function sanitizeAlbum(raw) {
  return String(raw || "")
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9_-]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 64);
}

function base64ToBytes(b64) {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

export async function onRequestPost(context) {
  if (!checkSameOrigin(context.request)) {
    return jsonResp({ error: "Cross-origin request blocked" }, 403);
  }

  const bucket = context.env.PICS_BUCKET;
  const secret = context.env.CALLYBOX_ORIGIN_SECRET;
  const origin = context.env.CALLYBOX_ORIGIN || "https://box.aahan.dev";
  if (!bucket || !secret) {
    return jsonResp({ error: "R2 binding or origin secret missing" }, 503);
  }

  const session = await verifyNativeSession(context.request, secret);
  if (!session) return jsonResp({ error: "Unauthorized" }, 401);
  if (session.role !== "owner") return jsonResp({ error: "Owner only" }, 403);

  const form = await context.request.formData();
  const album = sanitizeAlbum(form.get("album"));
  const files = form.getAll("photos").filter((f) => typeof f === "object" && f.size > 0);

  if (!album || files.length === 0) {
    return jsonResp({ error: "Album name and at least one photo required" }, 400);
  }
  if (files.length > MAX_FILES_PER_BATCH) {
    return jsonResp({ error: `Max ${MAX_FILES_PER_BATCH} photos per upload` }, 400);
  }

  let manifest = { base_url: "/media", total_bytes: 0, albums: [] };
  const existingObj = await bucket.get("index.json");
  if (existingObj) {
    try {
      manifest = await existingObj.json();
      if (!Array.isArray(manifest.albums)) manifest.albums = [];
      if (typeof manifest.total_bytes !== "number") manifest.total_bytes = 0;
    } catch {
      // Keep default
    }
  }

  if (manifest.total_bytes >= MAX_BUCKET_BYTES) {
    return jsonResp(
      { error: "Free-tier 5 GB safety cap reached. Delete old photos before uploading." },
      507
    );
  }

  let albumRec = manifest.albums.find((a) => a.name === album);
  if (!albumRec) {
    albumRec = { name: album, images: [] };
    manifest.albums.push(albumRec);
  }

  const ts = Math.floor(Date.now() / 1000);
  const uploaded = [];
  const cookieHeader = context.request.headers.get("cookie") || "";

  for (let i = 0; i < files.length; i++) {
    const file = files[i];
    if (file.size > MAX_FILE_BYTES) {
      return jsonResp({ error: `File ${file.name} exceeds 25 MB limit` }, 400);
    }

    const convertResp = await fetch(`${origin}/private/api/pics/convert`, {
      method: "POST",
      headers: {
        "x-aahan-origin-secret": secret,
        cookie: cookieHeader,
        "Content-Type": "application/octet-stream",
      },
      body: await file.arrayBuffer(),
    });
    const converted = await convertResp.json().catch(() => ({}));
    if (!convertResp.ok) {
      return jsonResp(
        { error: converted.error || `Conversion failed (${convertResp.status})` },
        502
      );
    }

    const thumbBytes = base64ToBytes(converted.thumb_b64);
    const fullBytes = base64ToBytes(converted.full_b64);
    const addedBytes = thumbBytes.byteLength + fullBytes.byteLength;

    if (manifest.total_bytes + addedBytes > MAX_BUCKET_BYTES) {
      return jsonResp(
        { error: "Upload would exceed 5 GB free-tier safety cap." },
        507
      );
    }

    const relPath = `${album}/${ts}-${i}.jpg`;
    await Promise.all([
      bucket.put(`thumbs/${relPath}`, thumbBytes, {
        httpMetadata: {
          contentType: "image/jpeg",
          cacheControl: "public, max-age=31536000, immutable",
        },
      }),
      bucket.put(`full/${relPath}`, fullBytes, {
        httpMetadata: {
          contentType: "image/jpeg",
          cacheControl: "public, max-age=31536000, immutable",
        },
      }),
    ]);

    albumRec.images.push(relPath);
    manifest.total_bytes += addedBytes;
    uploaded.push(relPath);
  }

  manifest.base_url = "/media";
  await bucket.put("index.json", JSON.stringify(manifest, null, 2), {
    httpMetadata: {
      contentType: "application/json; charset=utf-8",
      cacheControl: "public, max-age=60",
    },
  });

  const manifestUrl = new URL("/media/index.json", context.request.url).toString();
  context.waitUntil(caches.default.delete(new Request(manifestUrl, { method: "GET" })));

  return jsonResp({
    album,
    uploaded: uploaded.length,
    total_mb: Number((manifest.total_bytes / (1024 * 1024)).toFixed(2)),
    items: uploaded,
  });
}
