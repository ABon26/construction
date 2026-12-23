#!/usr/bin/env bash
# Update the construction app to the latest version on GitHub, and restart it.
# Usage on the server: ~/construction/update.sh
#
# The site is a Rust program. GitHub Actions builds it (the server is too small to compile) and puts the finished
# program on the branch `built`; this script downloads that program and puts it in a new container image.
set -euo pipefail
cd "$(dirname "$0")"

git fetch --quiet origin main built || {
    echo "Could not fetch from GitHub (the branch 'built' is made by GitHub Actions after the first merge to main)."
    exit 1
}
if [ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" ] && docker image inspect construction-construction > /dev/null 2>&1; then
    echo "Already up to date: $(git log -1 --format='%h %s')"
    exit 0
fi

# The program on `built` must be the one made from exactly this version of the code
want=$(git rev-parse origin/main)
have=$(git show origin/built:SOURCE_SHA 2> /dev/null | tr -d '[:space:]' || true)
if [ "$have" != "$want" ]; then
    echo "GitHub is still building this version (or the build failed): see the 'Actions' tab of the repository."
    echo "Wait a few minutes and run this again. The site was NOT changed."
    exit 1
fi

# Build the new version in a temporary folder first. The build stops when the program cannot start on this machine
# or does not start, so a broken version never replaces the running site.
new_version=$(mktemp -d)
build_log=$(mktemp)
trap 'rm -rf "$new_version" "$build_log"' EXIT
git archive origin/main | tar -x -C "$new_version"
git show origin/built:construction > "$new_version/construction-bin"
chmod 0755 "$new_version/construction-bin"
echo "Building the new version..."
if ! docker build --tag construction-check "$new_version" > "$build_log" 2>&1; then
    tail -n 25 "$build_log"
    echo "The new version has an error; nothing was updated."
    echo "(This machine's processor is: $(uname -m). The program on GitHub is built for x86_64.)"
    exit 1
fi
docker image rm construction-check > /dev/null 2>&1 || true

git merge --quiet --ff-only origin/main
# The build above is cached, so this is quick. Your data folder is not touched.
cp "$new_version/construction-bin" ./construction-bin
docker compose up -d --build
rm -f ./construction-bin
echo "Updated to: $(git log -1 --format='%h %s')"
