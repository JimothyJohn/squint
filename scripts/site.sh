#!/bin/sh
# Assemble the docs site: docs/src/<name>.html (a few header lines, then the
# page body) becomes docs/<name>.html with the shared head, navbar and footer.
# The assembled pages are committed, because `squint serve` embeds them.
#
#   scripts/site.sh           write docs/*.html
#   scripts/site.sh --check   exit 1 if a page on disk is out of date
#
# A source file starts with `key: value` lines (title, h1, eyebrow, lede) and
# a line holding only `---`; everything after that is the body. To add a page,
# add its source and a line to NAV below.
set -eu
cd "$(dirname "$0")/.."

# file|label, in navbar order.
NAV='index|Start here
how|How it reads
exact|No wrong reads
use|Using it
record|The record
embedded|The camera board
measured|Measured
glossary|Glossary'

field() { # field <name> <file>: the value of a header line
    sed -n "1,/^---\$/s/^$1: //p" "$2"
}

render() { # render <name>: the whole page on stdout
    src="docs/src/$1.html"
    title=$(field title "$src")
    cat <<EOF
<!doctype html>
<!-- Assembled by scripts/site.sh from docs/src/$1.html. Edit that file, then run make site. -->
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<title>squint · $title</title>
<link rel="stylesheet" href="assets/site.css">
</head>
<body>
<nav class="navbar" aria-label="squint docs">
  <div class="wrap">
    <a class="home" href="index.html">squint</a>
    <ul>
EOF
    echo "$NAV" | while IFS='|' read -r file label; do
        current=''
        [ "$file" = "$1" ] && current=' aria-current="page"'
        echo "      <li><a href=\"$file.html\"$current>$label</a></li>"
    done
    cat <<EOF
    </ul>
    <a class="live" href="../">live view</a>
  </div>
</nav>

<header class="band">
  <div class="wrap">
    <p class="eyebrow">$(field eyebrow "$src")</p>
    <h1>$(field h1 "$src")</h1>
    <p class="lede">$(field lede "$src")</p>
  </div>
</header>

<main>
EOF
    sed '1,/^---$/d' "$src"
    cat <<EOF
</main>

<footer><div class="wrap">squint docs. Sources in docs/src; <code>make site</code> assembles them and <code>squint serve</code> carries them at <code>/docs/</code>. The code is the authority: where a page and the source disagree, the page is wrong.</div></footer>
</body>
</html>
EOF
}

status=0
for name in $(echo "$NAV" | cut -d'|' -f1); do
    out="docs/$name.html"
    if [ "${1:-}" = "--check" ]; then
        if ! render "$name" | cmp -s - "$out"; then
            echo "stale: $out (run make site)" >&2
            status=1
        fi
    else
        render "$name" >"$out"
        echo "wrote $out"
    fi
done
exit $status
