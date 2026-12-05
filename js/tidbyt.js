export function run() {
  const img = document.getElementById("tidbyt-img");
  const placeholder = document.getElementById("tidbyt-placeholder");
  const statusEl = document.getElementById("tidbyt-status");
  if (!img || !statusEl) return () => {};

  let lastVersion = null;
  let stopped = false;

  const formatAge = (iso) => {
    if (!iso) return "";
    const diff = Math.max(0, Math.round((Date.now() - Date.parse(iso)) / 1000));
    if (diff < 60) return `${diff}s ago`;
    if (diff < 3600) return `${Math.floor(diff / 60)}m ago`;
    return `${Math.floor(diff / 3600)}h ago`;
  };

  const poll = async () => {
    if (stopped || document.hidden) return;
    try {
      const res = await fetch("/api/tidbyt/state.json", { cache: "no-store" });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const state = await res.json();

      if (state.version && state.version !== lastVersion) {
        lastVersion = state.version;
        img.src = `/api/tidbyt/display.webp?v=${encodeURIComponent(state.version)}`;
        img.hidden = false;
        if (placeholder) placeholder.hidden = true;
      }

      const label = state.source_ok ? "LIVE" : "STALE";
      const updated = state.updated_at ? ` · UPDATED ${formatAge(state.updated_at)}` : "";
      const seen = state.device_seen_at ? ` · DEVICE ${formatAge(state.device_seen_at)}` : "";
      statusEl.textContent = `STATUS: ${label}${updated}${seen}`;
    } catch {
      statusEl.textContent = "STATUS: CALLYBOX OFFLINE";
    }
  };

  poll();
  const timer = setInterval(poll, 5000);
  const onVis = () => {
    if (!document.hidden) poll();
  };
  document.addEventListener("visibilitychange", onVis);

  return () => {
    stopped = true;
    clearInterval(timer);
    document.removeEventListener("visibilitychange", onVis);
  };
}
