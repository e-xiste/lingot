#!/bin/sh
# The web server in the foreground; the e-mail worker beside it, restarted
# when it stops (time limit, memory limit or error).
set -e
cd /app
(
	while true; do
		php bin/console messenger:consume async --time-limit=3600 --memory-limit=128M --quiet || true
		sleep 1
	done
) &
exec frankenphp run --config /etc/frankenphp/Caddyfile
