# The Chromium extension's ID

`public-key.txt` (base64 SPKI DER, RSA-2048) is embedded as `"key"` in the Chromium manifest by
`build.mjs`, **only to give the extension a stable ID** wherever its folder is.

Resulting extension ID: **`chjpanhdhamhpmkpfoobpfpbcienngbc`**
(= first 32 hex chars of SHA-256(public key DER), mapped `0-9a-f` → `a-p`).

The native host allows this origin by default (`prism_native_host::CHROME_EXTENSION_ID`). It also
answers the ID used up to 1.3.17, which is the original Prism's in the Chrome Web Store
(`ORIGINAL_CHROME_EXTENSION_ID`), so that the app can say that extension needs replacing.

The private half was not kept: nothing is signed with it, and a Web Store or Edge Add-ons listing
gets its own ID (pass it to `prism-native-host register --extension-id-chrome <id>`).

Recompute the ID:

```
node -e "const c=require('crypto'),d=Buffer.from(require('fs').readFileSync('public-key.txt','utf8'),'base64');console.log([...c.createHash('sha256').update(d).digest('hex').slice(0,32)].map(x=>String.fromCharCode(97+parseInt(x,16))).join(''))"
```
