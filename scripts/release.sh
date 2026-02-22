#!/usr/bin/env bash
set -euo pipefail

usage() {
    echo "Usage: $0 <version>"
    echo ""
    echo "Examples:"
    echo "  $0 0.3.0"
    echo "  $0 v0.3.0    (v prefix is stripped automatically)"
    exit 1
}

[[ $# -eq 1 ]] || usage

# Strip leading 'v' if present
VERSION="${1#v}"

# Validate semver format
if ! [[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    echo "Error: '$VERSION' is not a valid semver (expected X.Y.Z)"
    exit 1
fi

TAG="v${VERSION}"

# Check for uncommitted changes
if ! git diff --quiet || ! git diff --cached --quiet; then
    echo "Error: working tree has uncommitted changes"
    exit 1
fi

# Check tag doesn't already exist
if git rev-parse "$TAG" >/dev/null 2>&1; then
    echo "Error: tag $TAG already exists"
    exit 1
fi

REPO_ROOT="$(git rev-parse --show-toplevel)"

# Bump version in both Cargo.toml files
for toml in "$REPO_ROOT"/crates/*/Cargo.toml; do
    sed -i "s/^version = \".*\"/version = \"${VERSION}\"/" "$toml"
    echo "Bumped $(realpath --relative-to="$REPO_ROOT" "$toml") → $VERSION"
done

# Update Cargo.lock to match
cargo generate-lockfile --quiet --manifest-path "$REPO_ROOT/Cargo.toml"

# Commit, tag, push
git add "$REPO_ROOT"/crates/*/Cargo.toml "$REPO_ROOT"/Cargo.lock
git commit -m "release: $TAG"
git tag -a "$TAG" -m "$TAG"
git push --follow-tags

echo ""
echo "Released $TAG"
