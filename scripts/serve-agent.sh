#!/bin/sh
# Runs `squint serve` as a LaunchAgent in the logged-in desktop session.
#
# Why: macOS only grants camera access to processes in the desktop (Aqua)
# session. An SSH shell is refused outright, with no prompt. A LaunchAgent in
# gui/<uid> can be started from SSH and still runs in the desktop session.
#
# First start: macOS shows a camera permission prompt for "squint" on the
# Mac's own display. Approve it once (at the Mac or over Screen Sharing).
# Rebuilding the binary can make macOS ask again.
#
#   scripts/serve-agent.sh start [device] [port]
#   scripts/serve-agent.sh stop | status | logs
set -eu

LABEL=io.advin.squint-serve
REPO=$(cd "$(dirname "$0")/.." && pwd)
PLIST="$HOME/Library/LaunchAgents/$LABEL.plist"
LOG="$HOME/Library/Logs/squint-serve.log"
DOMAIN="gui/$(id -u)"
BIN="$REPO/target/release/squint"

need_desktop() {
    if [ "$(stat -f%Su /dev/console)" != "$(id -un)" ]; then
        echo "no desktop session for $(id -un): log in at the Mac (or over Screen Sharing) first" >&2
        exit 1
    fi
}

case "${1:-}" in
start)
    DEVICE=${2:-0}
    PORT=${3:-8080}
    need_desktop
    if [ ! -x "$BIN" ]; then
        echo "build first: cargo build --release" >&2
        exit 1
    fi
    mkdir -p "$REPO/scans" "$(dirname "$PLIST")" "$(dirname "$LOG")"
    launchctl bootout "$DOMAIN/$LABEL" 2>/dev/null || true
    cat >"$PLIST" <<PLIST_EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>$LABEL</string>
  <key>ProgramArguments</key>
  <array>
    <string>$BIN</string>
    <string>serve</string>
    <string>--device</string><string>$DEVICE</string>
    <string>--port</string><string>$PORT</string>
    <string>--out</string><string>$REPO/scans/scans.jsonl</string>
  </array>
  <key>WorkingDirectory</key><string>$REPO</string>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><false/>
  <key>StandardOutPath</key><string>$LOG</string>
  <key>StandardErrorPath</key><string>$LOG</string>
</dict>
</plist>
PLIST_EOF
    : >"$LOG"
    launchctl bootstrap "$DOMAIN" "$PLIST"
    echo "started $LABEL; waiting for it to come up (approve the camera prompt on the Mac's display if one appears)"
    i=0
    while [ "$i" -lt 150 ]; do
        if grep -q '^squint serve: ' "$LOG" 2>/dev/null; then
            cat "$LOG"
            exit 0
        fi
        if grep -q '^error: ' "$LOG" 2>/dev/null; then
            cat "$LOG" >&2
            exit 1
        fi
        i=$((i + 1))
        sleep 1
    done
    echo "not up after 150 s; log follows" >&2
    cat "$LOG" >&2
    exit 1
    ;;
stop)
    launchctl bootout "$DOMAIN/$LABEL" 2>/dev/null && echo "stopped $LABEL" || echo "$LABEL was not running"
    rm -f "$PLIST"
    ;;
status)
    if launchctl print "$DOMAIN/$LABEL" 2>/dev/null | grep -E 'state =|pid =|last exit code'; then
        tail -n 3 "$LOG" 2>/dev/null || true
    else
        echo "$LABEL is not loaded"
        exit 1
    fi
    ;;
logs)
    exec tail -n 50 -f "$LOG"
    ;;
*)
    sed -n '2,14p' "$0" | sed 's/^# \{0,1\}//'
    exit 2
    ;;
esac
