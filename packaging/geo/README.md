# Server country database

`scripts/fetch-geo.mjs` puts `dbip-country.mmdb` here before a build; it is not committed (see
`.gitignore`). The app bundles everything in this folder as `geo/`.

IP Geolocation by DB-IP (https://db-ip.com), IP to Country Lite, licensed under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
