// Prism Relay site: the latest release's version and its Windows setup.
(() => {
  document.documentElement.classList.remove("no-js");
  const REPO = "NamasteIndia/prism-relay";

  // Sections fade in as they scroll into view.
  const io = "IntersectionObserver" in window
    ? new IntersectionObserver((entries) => entries.forEach((e) => {
        if (e.isIntersecting) { e.target.classList.add("in"); io.unobserve(e.target); }
      }), { threshold: 0.12 })
    : null;
  document.querySelectorAll(".reveal").forEach((el) => (io ? io.observe(el) : el.classList.add("in")));

  const ua = navigator.userAgent;
  const windows = /Windows/.test(ua);
  const label = document.getElementById("dl-label");
  if (!windows) label.textContent = "See all downloads";

  fetch(`https://api.github.com/repos/${REPO}/releases/latest`, { headers: { Accept: "application/vnd.github+json" } })
    .then((r) => (r.ok ? r.json() : Promise.reject(r.status)))
    .then((rel) => {
      document.getElementById("version").textContent = `Version ${rel.tag_name.replace(/^v/, "")}`;
      const pick = (re) => rel.assets.find((a) => re.test(a.name));
      const asset = windows ? pick(/_x64-setup\.exe$/) : null;
      if (asset) document.getElementById("dl-main").href = asset.browser_download_url;
    })
    .catch(() => {}); // The buttons already point at the releases page.
})();
