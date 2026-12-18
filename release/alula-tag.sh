#!/usr/bin/env bash
# 给当前提交打下一个 Alula 发布标签并推送，触发 .github/workflows/alula-build.yml 构建和发布。
#
# 标签是 `alula-v<VERSION>-<序号>`：序号取远端已有同版本标签中最大的加一，没有时为 1。
# 用法：bash release/alula-tag.sh [远端名，默认 origin]
set -euo pipefail

remote="${1:-origin}"
cd "$(git rev-parse --show-toplevel)"

if [[ -n "$(git status --porcelain --untracked-files=no)" ]]; then
  echo "有未提交的改动；标签只打在已提交的代码上，先提交或暂存。" >&2
  exit 1
fi
head="$(git rev-parse HEAD)"
if ! git branch -r --contains "$head" | grep -q "^ *$remote/"; then
  echo "当前提交 ${head:0:9} 还没推送到 $remote，先推送分支。" >&2
  exit 1
fi

version="$(tr -d '[:space:]' < VERSION)"
prefix="alula-v$version-"
last="$(git ls-remote --tags --refs "$remote" "refs/tags/$prefix*" |
  sed -n "s|.*refs/tags/$prefix\([0-9][0-9]*\)$|\1|p" | sort -n | tail -1)"
tag="$prefix$(( ${last:-0} + 1 ))"

git tag -a "$tag" -m "Alula ${tag#alula-v}"
git push "$remote" "refs/tags/$tag"
echo "已推送 $tag，构建和发布见 GitHub 的 Actions。"
