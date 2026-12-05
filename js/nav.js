export function closeAllDropdowns() {
  document.querySelectorAll("#top-nav .dropdown.open").forEach((dd) => {
    dd.classList.remove("open");
    const btn = dd.querySelector(".dropbtn");
    if (btn) btn.setAttribute("aria-expanded", "false");
  });
}

export function updateActiveNav(pathname) {
  const normalized = pathname.endsWith("/") ? pathname : `${pathname}/`;
  document.querySelectorAll("#top-nav a").forEach((link) => {
    if (link.closest(".nav-logo")) return;
    const href = link.getAttribute("href");
    const isCurrent =
      href === "/"
        ? normalized === "/"
        : normalized === href || normalized.startsWith(href);
    if (isCurrent) {
      link.setAttribute("aria-current", "page");
    } else {
      link.removeAttribute("aria-current");
    }
  });
}

export function initNav() {
  const nav = document.getElementById("top-nav");
  if (!nav) return;

  nav.querySelectorAll(".dropdown").forEach((dd) => {
    const btn = dd.querySelector(".dropbtn");
    if (!btn) return;

    btn.addEventListener("click", (e) => {
      e.preventDefault();
      e.stopPropagation();
      const willOpen = !dd.classList.contains("open");
      closeAllDropdowns();
      if (willOpen) {
        dd.classList.add("open");
        btn.setAttribute("aria-expanded", "true");
      }
    });
  });

  document.addEventListener("click", (e) => {
    if (!e.target.closest("#top-nav .dropdown")) {
      closeAllDropdowns();
    }
  });

  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") {
      closeAllDropdowns();
    }
  });
}
