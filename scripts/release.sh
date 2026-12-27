#!/bin/bash
# 用法：npm run release -- 0.26.1 [--prepare]
# --prepare 只同步版本，供本机构建、核验并签名。默认流程继续提交和推送标签。

set -e

VERSION="$1"
if [ -n "$2" ] && [ "$2" != "--prepare" ]; then
  echo "未知的发布参数：$2"
  exit 1
fi
if [ -z "$VERSION" ]; then
  git fetch --tags --quiet
  echo "Latest tag: $(git tag -l 'v*' --sort=-v:refname | head -1)"
  read -rp "New tag (e.g. 0.14.2 or v0.14.2): " VERSION
fi
VERSION="${VERSION#v}"

# ── Validate ──────────────────────────────────────────────────────────────────

if [ -z "$VERSION" ]; then
  echo "Usage: $0 <version>"
  echo "  Example: $0 0.3.0"
  exit 1
fi

if ! echo "$VERSION" | grep -qE '^[0-9]+\.[0-9]+\.[0-9]+$'; then
  echo "Error: version must be X.Y.Z (e.g. 0.3.0) — no 'v' prefix"
  exit 1
fi

TAG="v$VERSION"

# Check we're on main and up to date
BRANCH=$(git branch --show-current)
if [ "$BRANCH" != "main" ]; then
  echo "Error: must be on main branch (currently on '$BRANCH')"
  exit 1
fi

git fetch origin main --quiet
LOCAL=$(git rev-parse HEAD)
REMOTE=$(git rev-parse origin/main)
if [ "$LOCAL" != "$REMOTE" ]; then
  echo "Error: local main is not up to date with origin/main — run 'git pull' first"
  exit 1
fi

# Check tag doesn't already exist
if git rev-parse "$TAG" >/dev/null 2>&1; then
  echo "Error: tag $TAG already exists"
  exit 1
fi

echo "Releasing $TAG..."

# ── Bump versions ─────────────────────────────────────────────────────────────

# 1. src-tauri/Cargo.toml (cross-platform sed: macOS needs '', GNU doesn't)
if [[ "$OSTYPE" == "darwin"* ]]; then
  sed -i '' "s/^version = \".*\"/version = \"$VERSION\"/" src-tauri/Cargo.toml
else
  sed -i "s/^version = \".*\"/version = \"$VERSION\"/" src-tauri/Cargo.toml
fi

# 同步应用清单和前端锁文件，避免改动无关的格式。
python -c "
import json, re
from pathlib import Path
for file in ['src-tauri/tauri.conf.json', 'package.json', 'package-lock.json']:
    path = Path(file)
    text = path.read_text(encoding='utf-8')
    count = 2 if file == 'package-lock.json' else 1
    text = re.sub(r'(\"version\": )\"[^\"]+\"', r'\g<1>\"$VERSION\"', text, count=count)
    data = json.loads(text)
    assert data['version'] == '$VERSION'
    if file == 'package-lock.json':
        assert data['packages']['']['version'] == '$VERSION'
    path.write_text(text, encoding='utf-8', newline='\\n')
"

echo "Bumped version to $VERSION in all 3 files."

# 4. src-tauri/Cargo.lock (the tide package entry)
python -c "
import re
p = 'src-tauri/Cargo.lock'
with open(p, encoding='utf-8', newline='') as f:
    s = f.read()
# \r?\n: the file is opened with newline='' so CRLF survives verbatim, and on
# Windows checkouts a bare \n never matches.
s, n = re.subn(r'(name = \"tide\"\r?\nversion = \")[^\"]*(\")', r'\g<1>$VERSION\g<2>', s, count=1)
if n != 1:
    raise SystemExit('Error: could not find the tide version in Cargo.lock')
with open(p, 'w', encoding='utf-8', newline='') as f:
    f.write(s)
"
echo "Bumped tide version in Cargo.lock."

# ── Verify consistency ────────────────────────────────────────────────────────

CARGO_VERSION=$(grep '^version' src-tauri/Cargo.toml | head -1 | sed 's/version = "\(.*\)"/\1/')
TAURI_VERSION=$(python -c "import json; print(json.load(open('src-tauri/tauri.conf.json'))['version'])")
NPM_VERSION=$(node -p "require('./package.json').version")
LOCK_VERSION=$(grep -A1 'name = "tide"' src-tauri/Cargo.lock | grep '^version' | sed 's/version = "\(.*\)"/\1/' | tr -d '\r')

if [ "$CARGO_VERSION" != "$VERSION" ] || [ "$TAURI_VERSION" != "$VERSION" ] || [ "$NPM_VERSION" != "$VERSION" ] || [ "$LOCK_VERSION" != "$VERSION" ]; then
  echo "Error: version mismatch after bump — check files manually"
  echo "  Cargo.toml:       $CARGO_VERSION"
  echo "  tauri.conf.json:  $TAURI_VERSION"
  echo "  package.json:     $NPM_VERSION"
  echo "  Cargo.lock:       $LOCK_VERSION"
  exit 1
fi

if [ "$2" = "--prepare" ]; then
  echo "已同步 $TAG，未提交或推送。"
  exit 0
fi

# ── Commit, tag, push ─────────────────────────────────────────────────────────
# Note: the pre-commit hook runs all checks (svelte-check, vitest, cargo fmt,
# cargo clippy, cargo test) before the commit is created.

git add src-tauri/Cargo.toml src-tauri/Cargo.lock src-tauri/tauri.conf.json package.json package-lock.json
git commit -m "chore: bump version to $VERSION"
git tag "$TAG"
git push origin main
git push origin "$TAG"

echo ""
echo "已推送标签 $TAG"
echo "已启用远程签名时可在 https://github.com/kerntau/Tide/actions 查看构建进度。"
echo "未启用远程签名时，请发布本地签名包和配套更新清单。"
