# Notes for Claude: the NamasteIndia fork of Prism

This is a fork of FortoGraphy/prism-download-manager. In-app updates come from this fork's
releases (`app/src-tauri/tauri.conf.json` → `plugins.updater`), signed with the fork's own key
(the `TAURI_SIGNING_PRIVATE_KEY` / `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` secrets).

## Fork additions

- Cloudflare Worker relay for downloads, and torrents through it (beta): `crates/prism-engine/src/http/relay.rs`,
  `crates/prism-engine/src/tunnel.rs`, Worker in `relay/cloudflare-worker.js`, guide in `relay/README.md`.
- Glass and motion layer: `app/src/styles/glass.css` (loaded last in `app/src/main.tsx`).
- `release.yml` publishes without signing secrets and Authenticode-signs Windows builds when
  `WINDOWS_CERTIFICATE` is set (`scripts/sign-windows.ps1`).

## Releasing

1. Bump the version in `Cargo.toml` (workspace), the prism-* entries in `Cargo.lock`,
   `app/package.json`, `app/package-lock.json` (top two entries) and `app/src-tauri/tauri.conf.json`.
2. Add `## What's new in <version>` at the top of `docs/RELEASE_NOTES.md` and update its `# Prism <version>` title.
3. The owner publishes a GitHub release with tag `v<version>` on `main` (sessions here cannot
   create tags). `release.yml` attaches the installers, `latest.json` and the notes.

## Open items: check these at the next update

- [ ] **macOS builds.** In the v1.3.5 release run, both macOS jobs (`macos-15`) were never given a
      runner and were cancelled after 15 minutes, so the release has no macOS files and the run
      shows as failed. Find out why (runner availability or plan limits) and either fix it or drop
      macOS from the matrix in `.github/workflows/release.yml`.
- [ ] **Release page text.** Right after publishing, the v1.3.5 page showed only "Full Changelog"
      until the workflow finished. Check that the notes appear on the next release; if they
      don't, set them with `gh release edit --notes-file release-body.md` in the publish job.
- [ ] **Windows code signing.** The installers are not Authenticode-signed (SmartScreen warns).
      Waiting on the owner to get a certificate and add `WINDOWS_CERTIFICATE` and
      `WINDOWS_CERTIFICATE_PASSWORD`.
- [ ] **Relay speed.** Downloads through the Worker ran at about 200 kbps versus 4 MB/s direct for one
      host. The Worker's `?test=1` and `?test=down` checks are there to show which leg is slow;
      results not yet received.
- [ ] **Broken Worker.** `empty-forest-32fd.troytorrentss.workers.dev` returned Error 1101 even
      for a hello-world script, so the fault is in that Worker or its account, not the code.
      `lively-fire-8370` works.
