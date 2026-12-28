First start of Prism
====================
Prism isn't notarized by Apple (that needs a paid developer account), so macOS blocks it
the first time. Allow it once: in Terminal run

    xattr -dr com.apple.quarantine /Applications/Prism.app

or open Prism, then System Settings -> Privacy & Security -> "Open Anyway".

Prism browser extension
=======================

Chrome, Edge, Brave, Opera, Vivaldi, Helium:

1. Open chrome://extensions (edge://extensions, ...). Remove any "Prism" that is there.
2. Turn on "Developer mode", click "Load unpacked" and choose the folder Prism Relay shows in
   Settings -> Browser integration.
3. Pin the Prism Relay icon (puzzle icon -> pin). It should say "Connected".

Prism Relay walks you through this on first start. After an update, click the reload arrow next
to the extension on that page.

Firefox and Zen (until the browser restarts)
1. Open about:debugging#/runtime/this-firefox
2. "Load Temporary Add-on..." -> pick manifest.json in the folder Prism Relay shows in
   Settings -> Browser integration (~/Library/Application Support/Prism/extension/firefox).
   Firefox forgets temporary add-ons on restart.
