Prism Relay browser extension
=============================

  Chrome / Edge / Brave / Opera / Vivaldi / Helium / Chromium
    Open chrome://extensions (edge://extensions, ...), turn on "Developer mode", click
    "Load unpacked" and choose the `chromium` folder Prism Relay shows in Settings ->
    Browser integration. Remove any "Prism" that is there first.

  Firefox / Zen (until the browser restarts)
    about:debugging#/runtime/this-firefox -> "Load Temporary Add-on" -> manifest.json
    in the `firefox` folder Prism Relay shows in Settings -> Browser integration,
    or prism-firefox.zip from the release page, unzipped into a folder that stays.

Prism Relay registers its native messaging host automatically. Open Prism Relay -> Settings ->
Browser integration to check the status or repair it with one click.
