# Connector app icons (Dec 6 2026)
The atlas-rn repo (ddcb8dac6, read only) has NO Oura, WHOOP, Apple Health or Health Connect icon. The Connections cards in app/connections.tsx are text only, and git ls-files finds no connector logo in assets/, website/ or components/. So every icon below is the brand's own published app icon, fetched on Dec 6 2026. Each is resized to 512px and given the standard rounded-square mask (radius 22.37%). No other edit.

| File | Brand | Source | Raw file |
|---|---|---|---|
| oura.png | Oura | Apple App Store listing "Oura" (Oura Health Oy, com.ouraring.oura, id 1043837948), 1024px app icon via the iTunes lookup/search artwork URL | raw/oura-appstore-1024.png |
| apple-health.png | Apple Health | Apple App Store listing "Apple Health" (Apple Inc., com.apple.Health, id 1242545199), 1024px app icon | raw/applehealth-appstore-1024.png |
| health-connect.png | Health Connect | Google Play listing for com.google.android.apps.healthdata ("Health Connect by Android"), 512px store icon (play-lh.googleusercontent.com, og:image) | raw/healthconnect-play-512.png |

Notes
- Use only to name the connector it belongs to, beside that connector's own card or chart label. Never alone as an endorsement, never on another source's data.
- Apple's HealthKit guidelines restrict use of the Apple Health icon to showing a working integration; the reel shows exactly that. Branding sign-off request flags this.
- No Samsung asset. No Google Health, FatSecret or Output Sports asset.

## Added Dec 12 2026 (reel-kit)
| File | Brand | Source | Raw file |
|---|---|---|---|
| samsung-health.png | Samsung Health | Google Play listing for com.sec.android.app.shealth ("Samsung Health - Apps on Google Play"), 512px store icon (play-lh.googleusercontent.com og:image, requested at =s512), fetched Dec 12 2026 | raw/samsunghealth-play-512.png |

- Same treatment as the others: the standard rounded-square mask (radius 22.37%), no other edit. Its alpha matches health-connect.png's mask to 0.11% MAE.
- This re-fetches the icon the health connectors reel v5 used (Dec 6 2026), whose copy was deleted with ~/reels. Atlas has no Samsung Health connector of its own; Samsung Health data reaches Atlas through Health Connect. Maddisen approved showing it in that reel on Dec 6 2026.

## Removed Dec 12 2026
- whoop.png and raw/whoop-appstore-1024.png are not in the kit: the WHOOP connector is not live, so the final connector reel (v5) dropped WHOOP and no reel may show it.
