// Pirlo original: https://pirllotv.hair/wp-content/uploads/futbol-agenda/agenda.json
// Pirlo alternativo: https://pirlotvonoine.site/api/agenda (contrato events).
// Angulo HTML: https://alangulotv.cx/agenda.php (carga la misma agenda JS).
// Respaldos pendientes: alangulotv.st y alangulotv.net.
// Adstrim respaldo: https://adstrim.site/api/matches (sin DNS el 2026-11-29).
// El build nativo lee endpoints y nativeMedia como objetos compatibles con JSON.
export const endpoints = {
  "agenda18": ["https://api.wqxag.com/diaries.json", "https://agenda18.com/agenda.json"],
  "pirlo": ["https://pirlootv.rest/wp-content/uploads/futbol-agenda/agenda.json"],
  "angulotv": {"scripts": ["https://alangulotv.cx/eventos.js"]},
  "adstrim": ["https://adstrim.quest/api/matches"],
  "streamx": ["https://streamx723.sbs/json/agenda888.json"]
} as const

export const nativeMedia = {
  "catalogs": [],
  "approved": [{"origin": "https://test-streams.mux.dev", "pathPrefix": "/x36xhzz/"}],
  "demo": "https://test-streams.mux.dev/x36xhzz/x36xhzz.m3u8"
} as const

// Programación de las semifinales contrastada con ADN Deportes.
// Programación de la fecha 30 contrastada con BioBioChile (2026-12-01).
export const nativeClub = {
  "teamId": "4139",
  "fixtures": "https://site.api.espn.com/apis/site/v2/sports/soccer/all/teams/4139/schedule?fixture=true",
  "crest": "https://a.espncdn.com/i/teamlogos/soccer/500/4139.png",
  "coverage": [
    {
      "eventId": "401936514",
      "day": "2026-12-03",
      "video": "TV: TNT Sports Premium · Streaming: HBO Max",
      "references": ["https://streamx723.sbs/global1.php?channel=tntsportscl"]
    },
    {
      "eventId": "401850714",
      "day": "2026-12-06",
      "video": "Streaming: HBO Max"
    },
    {
      "eventId": "401936513",
      "day": "2026-12-10",
      "video": "TV: TNT Sports Premium · Streaming: HBO Max"
    }
  ]
} as const

export const guide = {
  timeZone: 'America/Santiago',
  routes: { agenda: '/api/agenda', manifest: '/guide.webmanifest', worker: '/guide-sw.js' },
  embed: { path: '/embed/eventos.html', param: 'r' },
  ttl: { today: 45_000, future: 1_800_000, maxTodayAge: 180_000, signal: 180_000 },
  timeout: { source: 8_000, signal: 8_000, stall: 12_000 },
  verificationConcurrency: 3,
  redirectLimit: 1,
} as const
