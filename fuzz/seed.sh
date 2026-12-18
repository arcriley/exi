#!/bin/sh
# Fills fuzz/corpus/<target> from the fixtures, and from fixtures/w3c
# when it is there. Targets that read a flags byte first get 0 or 1
# prepended. Run from the repository root; the corpus is git-ignored.
set -eu
c=fuzz/corpus
mkdir -p $c/xml $c/exi $c/exig $c/xsd $c/roundtrip $c/learn $c/cdom

# $1 target, $2 flags byte (octal, or "" for none), then files.
add() {
    t=$1 f=$2; shift 2
    for x in "$@"; do
        [ -f "$x" ] || continue
        out=$c/$t/$(printf '%s' "$x" | cksum | cut -d' ' -f1)
        if [ -n "$f" ]; then
            { printf "\\$f"; head -c 65536 "$x"; } > "$out"
        else
            head -c 65536 "$x" > "$out"
        fi
    done
}

xml=$(find fixtures/input fixtures/w3c/data -type f \( -name '*.xml' -o -name '*.svg' -o -name '*.xhtml' \) 2>/dev/null || true)
add xml 0 $xml
add roundtrip 0 $xml
add learn 0 $xml
add cdom "" $xml
add exi 0 $(find fixtures/exificient -name '*.exi' ! -name '*complex*' 2>/dev/null) \
    $(find fixtures/w3c/data -name '*.exi' 2>/dev/null | head -400)
add exi 1 $(find fixtures/exificient -name '*complex*.exi' 2>/dev/null)
add exig "" fixtures/input/*.exig schemas/*.exig
add xsd "" $(find fixtures/input -name '*.xsd') $(find fixtures/w3c/data -name '*.xsd' 2>/dev/null | head -400)

for t in xml exi exig xsd roundtrip learn cdom; do
    printf '%-10s %s\n' $t "$(ls $c/$t | wc -l)"
done
