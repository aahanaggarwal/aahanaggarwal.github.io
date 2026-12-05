export function run() {
  const form = document.getElementById("guestbook-form");
  const list = document.getElementById("guestbook-list");
  const statusEl = document.getElementById("gb-status");
  if (!form || !list) return () => {};

  let stopped = false;

  const renderEntries = (entries) => {
    list.innerHTML = "";
    if (!entries.length) {
      const li = document.createElement("li");
      li.textContent = "No transmissions yet.";
      list.appendChild(li);
      return;
    }
    for (const entry of entries) {
      const li = document.createElement("li");
      const meta = document.createElement("span");
      meta.className = "date";
      const date = (entry.created_at || "").slice(0, 10);
      meta.textContent = `[${date}] ${entry.name || "anonymous"}: `;

      const msg = document.createElement("span");
      msg.textContent = entry.message || "";

      li.append(meta, msg);
      list.appendChild(li);
    }
  };

  const loadEntries = async () => {
    try {
      const res = await fetch("/api/guestbook", { cache: "no-store" });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const data = await res.json();
      if (!stopped) renderEntries(data.entries || []);
    } catch {
      if (!stopped) {
        list.innerHTML = "<li>Callybox offline — guestbook temporarily unavailable.</li>";
      }
    }
  };

  const onSubmit = async (e) => {
    e.preventDefault();
    const nameInput = document.getElementById("gb-name");
    const msgInput = document.getElementById("gb-message");
    const message = msgInput?.value.trim() || "";
    const name = nameInput?.value.trim() || "anonymous";
    if (!message) return;

    if (statusEl) statusEl.textContent = "TRANSMITTING...";
    try {
      const res = await fetch("/api/guestbook", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ name, message }),
      });
      const data = await res.json().catch(() => ({}));
      if (!res.ok) {
        throw new Error(data.error || `HTTP ${res.status}`);
      }
      if (msgInput) msgInput.value = "";
      if (statusEl) statusEl.textContent = "TRANSMISSION LOGGED.";
      await loadEntries();
    } catch (err) {
      if (statusEl) statusEl.textContent = `ERROR: ${err.message}`;
    }
  };

  form.addEventListener("submit", onSubmit);
  loadEntries();

  return () => {
    stopped = true;
    form.removeEventListener("submit", onSubmit);
  };
}
