// Prism Relay site: the latest release's version and the right download for this system.
(() => {
  document.documentElement.classList.remove("no-js");
  const REPO = "NamasteIndia/prism-download-manager";

  // Sections fade in as they scroll into view.
  const io = "IntersectionObserver" in window
    ? new IntersectionObserver((entries) => entries.forEach((e) => {
        if (e.isIntersecting) { e.target.classList.add("in"); io.unobserve(e.target); }
      }), { threshold: 0.12 })
    : null;
  document.querySelectorAll(".reveal").forEach((el) => (io ? io.observe(el) : el.classList.add("in")));

  const ua = navigator.userAgent;
  const linux = /Linux/.test(ua) && !/Android/.test(ua);
  const mac = /Mac OS X/.test(ua) && !/iPhone|iPad/.test(ua);
  const label = document.getElementById("dl-label");
  if (linux) label.textContent = "Download for Linux";
  if (mac) label.textContent = "See all downloads";

  fetch(`https://api.github.com/repos/${REPO}/releases/latest`, { headers: { Accept: "application/vnd.github+json" } })
    .then((r) => (r.ok ? r.json() : Promise.reject(r.status)))
    .then((rel) => {
      document.getElementById("version").textContent = `Version ${rel.tag_name.replace(/^v/, "")}`;
      const pick = (re) => rel.assets.find((a) => re.test(a.name));
      const asset = linux ? pick(/\.AppImage$/) : mac ? null : pick(/_x64-setup\.exe$/);
      if (asset) document.getElementById("dl-main").href = asset.browser_download_url;
    })
    .catch(() => {}); // The buttons already point at the releases page.
})();
