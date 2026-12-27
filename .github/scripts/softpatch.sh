#!/usr/bin/env bash
# Checks and publishes a soft patch, see "Making a soft patch" in CONTRIBUTING.md.
#   softpatch.sh check   TAG         does everything agree? prints version and number
#   softpatch.sh publish TAG FILE    puts the program where running copies look for it
set -euo pipefail
what=$1 tag=$2
no() { echo "::error::$1" >&2; exit 1; }

[[ $tag =~ ^softpatch-([0-9]+\.[0-9]+\.[0-9]+)-([1-9][0-9]*)$ ]] || no "the tag has to look like softpatch-0.3.1-1"
v=${BASH_REMATCH[1]} n=${BASH_REMATCH[2]}
git fetch -q origin main

if [ "$what" = check ]; then
    grep -qxF "version = \"$v\"" Cargo.toml || no "Cargo.toml has another version than $v"
    git merge-base --is-ancestor "v$v" HEAD || no "this is not built on the release v$v"
    # Everybody can read what arrives by itself, before it does.
    git show origin/main:SOFTPATCHES.md | awk -v h="$v+$n" '/^## /{on = ($2 == h)} on && /^- /{found = 1} END{exit !found}' || no "SOFTPATCHES.md on main says nothing about $v+$n"
    if git fetch -q origin softpatches 2>/dev/null; then
        last=$(git show FETCH_HEAD:latest.json | tr -d '\r' | sed -nE 's/.*"version": "([^"]+)", "patch": ([0-9]+).*/\1 \2/p')
        [ -n "$last" ] || no "latest.json on softpatches cannot be read"
        read -r lv ln <<< "$last"
        [ "$(printf '%s\n' "$lv" "$v" | sort -V | tail -1)" = "$v" ] || no "there are soft patches for the newer $lv already"
        [ "$lv" != "$v" ] || [ "$n" -gt "$ln" ] || no "$v+$ln is out already"
    fi
    echo "$v $n"
    exit
fi

file=$3 new=$(mktemp -d)
cp "$file" "$new/smoove-$v-$n.exe"
sum=$(sha256sum < "$file" | cut -c1-64)
printf '{ "version": "%s", "patch": %s, "size": %s, "sha256": "%s" }\n' "$v" "$n" "$(wc -c < "$file" | tr -d ' ')" "$sum" > "$new/latest.json"
git show origin/main:SOFTPATCHES.md > "$new/README.md"
# One commit without a past, so that old programs do not pile up. By whoever made the patch.
export GIT_AUTHOR_NAME GIT_AUTHOR_EMAIL GIT_COMMITTER_NAME GIT_COMMITTER_EMAIL GIT_INDEX_FILE
GIT_AUTHOR_NAME=$(git log -1 --format=%an) GIT_AUTHOR_EMAIL=$(git log -1 --format=%ae)
GIT_COMMITTER_NAME=$GIT_AUTHOR_NAME GIT_COMMITTER_EMAIL=$GIT_AUTHOR_EMAIL GIT_INDEX_FILE=$new/index
for f in "smoove-$v-$n.exe" latest.json README.md; do
    git update-index --add --cacheinfo "100644,$(git hash-object -w --no-filters "$new/$f"),$f"
done
git push --force origin "$(git commit-tree "$(git write-tree)" -m "Soft patch $v+$n"):refs/heads/softpatches"
