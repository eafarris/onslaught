#!/usr/bin/env python3
"""Bundle the game into one self-contained HTML file.

Produces:
  docs/onslaught.html   the whole game in one file (wasm + JS + icon inlined)
  docs/index.html       same file, for hosting
  docs/sw.js            service worker: lets the hosted copy run offline
                        after it has been added to the iPad's Home Screen
"""
import base64, gzip, hashlib, io, json, pathlib, sys

root = pathlib.Path(__file__).resolve().parent.parent
web, dist = root / "web", root / "docs"
dist.mkdir(exist_ok=True)

wasm = (web / "onslaught.wasm").read_bytes()
gljs = (web / "gl.js").read_text()
version = hashlib.sha256(wasm + gljs.encode()).hexdigest()[:12]

def icon_png(size):
    from PIL import Image, ImageDraw
    s = size / 180
    im = Image.new("RGB", (size, size), (11, 13, 20))
    d = ImageDraw.Draw(im)
    d.rectangle([20 * s, 0, 160 * s, size], fill=(23, 26, 36))
    import random
    rnd = random.Random(7)
    for _ in range(38):  # the horde
        x, y = rnd.uniform(30, 150) * s, rnd.uniform(8, 92) * s
        r = 6 * s
        d.ellipse([x - r, y - r, x + r, y + r], fill=(217, 46, 64))
    for i in range(22):  # the squad (sunflower)
        import math
        rr, a = 7 * math.sqrt(i), i * 2.39996
        x, y = 90 * s + rr * math.cos(a) * s, 140 * s + rr * math.sin(a) * 0.55 * s
        d.rectangle([x - 3 * s, y - 4 * s, x + 3 * s, y + 4 * s], fill=(89, 217, 115))
        d.ellipse([x - 2.5 * s, y - 8 * s, x + 2.5 * s, y - 3 * s], fill=(250, 212, 166))
    for i in range(7):  # bullets
        x = (62 + i * 9) * s
        d.rectangle([x, 98 * s, x + 2 * s, 110 * s], fill=(255, 209, 64))
    buf = io.BytesIO()
    im.save(buf, "PNG", optimize=True)
    return base64.b64encode(buf.getvalue()).decode()

icon180 = icon_png(180)
manifest = {
    "name": "Onslaught", "short_name": "Onslaught", "display": "fullscreen",
    "orientation": "portrait", "background_color": "#0b0d14", "theme_color": "#0b0d14",
    "start_url": ".", "icons": [{"src": "data:image/png;base64," + icon_png(512),
                                 "sizes": "512x512", "type": "image/png"}],
}
wasm_b64 = base64.b64encode(gzip.compress(wasm, 9, mtime=0)).decode()

html = f"""<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>Onslaught</title>
<meta name="viewport" content="width=device-width, initial-scale=1, maximum-scale=1, user-scalable=no, viewport-fit=cover">
<meta name="apple-mobile-web-app-capable" content="yes">
<meta name="mobile-web-app-capable" content="yes">
<meta name="apple-mobile-web-app-status-bar-style" content="black-translucent">
<meta name="apple-mobile-web-app-title" content="Onslaught">
<meta name="theme-color" content="#0b0d14">
<link rel="apple-touch-icon" href="data:image/png;base64,{icon180}">
<link rel="icon" href="data:image/png;base64,{icon180}">
<link rel="manifest" href="data:application/manifest+json;base64,{base64.b64encode(json.dumps(manifest).encode()).decode()}">
<style>
  html, body, canvas {{
    margin: 0; padding: 0; width: 100%; height: 100%;
    overflow: hidden; position: fixed; inset: 0; background: #0b0d14;
    touch-action: none; overscroll-behavior: none;
    -webkit-user-select: none; user-select: none;
    -webkit-touch-callout: none; -webkit-tap-highlight-color: transparent;
  }}
  canvas:focus {{ outline: none; }}
  #msg {{ position: fixed; inset: 0; display: flex; align-items: center; justify-content: center;
         color: #ffd140; font: 20px -apple-system, sans-serif; text-align: center; padding: 2em; pointer-events: none; }}
</style>
</head>
<body>
<canvas id="glcanvas" tabindex="1"></canvas>
<div id="msg">Loading…</div>
<script>
{gljs}
</script>
<script>
// Onslaught build {version}
(async () => {{
  const msg = document.getElementById("msg");
  try {{
    for (const ev of ["touchmove", "gesturestart", "dblclick", "contextmenu"])
      document.addEventListener(ev, e => e.preventDefault(), {{ passive: false }});
    const gz = Uint8Array.from(atob("{wasm_b64}"), c => c.charCodeAt(0));
    const wasm = await new Response(
      new Blob([gz]).stream().pipeThrough(new DecompressionStream("gzip"))).arrayBuffer();
    // gl.js fetches the wasm by name; hand it the embedded bytes instead.
    const realFetch = window.fetch;
    window.fetch = (url, ...rest) => url === "onslaught.wasm"
      ? Promise.resolve(new Response(wasm, {{ headers: {{ "Content-Type": "application/wasm" }} }}))
      : realFetch(url, ...rest);
    load("onslaught.wasm");
    msg.remove();
  }} catch (e) {{
    msg.textContent = "Couldn't start the game: " + e + " (needs iPadOS 16.4 or newer)";
  }}
  // When hosted (not opened as a local file), cache for offline play.
  if ("serviceWorker" in navigator && location.protocol.startsWith("http"))
    navigator.serviceWorker.register("sw.js").catch(() => {{}});
}})();
</script>
</body>
</html>
"""
(dist / "onslaught.html").write_text(html)
(dist / "index.html").write_text(html)
(dist / ".nojekyll").write_text("")
# the bundled font's license travels with the published game
(dist / "MidnightLetters-OFL.txt").write_text((root / "fonts" / "MidnightLetters-OFL.txt").read_text(encoding="utf-8-sig"))
(dist / "sw.js").write_text(f"""// Onslaught offline cache, build {version}
const CACHE = "onslaught-{version}";
const FILES = ["./", "index.html", "onslaught.html"];
self.addEventListener("install", e => {{
  e.waitUntil(caches.open(CACHE).then(c => c.addAll(FILES)).then(() => self.skipWaiting()));
}});
self.addEventListener("activate", e => {{
  e.waitUntil(caches.keys()
    .then(keys => Promise.all(keys.filter(k => k !== CACHE).map(k => caches.delete(k))))
    .then(() => self.clients.claim()));
}});
// Network first, so an update shows up on the very next launch; fall back
// to the saved copy when offline or the network is too slow.
self.addEventListener("fetch", e => {{
  if (e.request.method !== "GET") return;
  const fromCache = () => caches.match(e.request, {{ ignoreSearch: true }});
  const net = fetch(e.request).then(r => {{
    if (r.ok) {{ const copy = r.clone(); caches.open(CACHE).then(c => c.put(e.request, copy)); }}
    return r;
  }});
  const slow = new Promise(res => setTimeout(res, 4000)).then(fromCache);
  e.respondWith(Promise.race([net.catch(fromCache), slow.then(r => r || net)])
    .then(r => r || fromCache()));
}});
""")
kb = (dist / "onslaught.html").stat().st_size / 1024
print(f"docs/onslaught.html  {kb:.0f} KB  (build {version})")
