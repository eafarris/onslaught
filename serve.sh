#!/bin/sh
# Serve ./web on your local network so an iPad on the same Wi-Fi can open it.
cd "$(dirname "$0")/web"
PORT=${PORT:-8080}
IP=$(ipconfig getifaddr en0 2>/dev/null || ipconfig getifaddr en1 2>/dev/null || echo localhost)
echo "On the iPad, open:  http://$IP:$PORT"
exec python3 -m http.server "$PORT" --bind 0.0.0.0
