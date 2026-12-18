#!/usr/bin/env bash
# Alula 的 Linux 包：一个 tar.gz 和一个 deb，供 `.github/workflows/alula-build.yml` 使用。
#
# 不签名，不带远端服务进程（SSH 远程暂不可用），不检查更新。程序放在 /usr/lib/alula，
# /usr/bin/alula 是指向它的链接：Winc 的 deb 也带 /usr/bin/winc-pty，两个包要能同时安装。
# 主程序按自身的真实位置查找 winc-pty，经过链接启动时同样找得到。
#
# 用法：alula.sh <Rust 目标>，在 `cargo xtask icons target/<目标>/release/bundle/icons` 之后运行。
set -euo pipefail
target="${1:?a Rust target triple is required}"
root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
source release/linux/target.sh
source release/linux/baseline.env
version="$(node release/common/version.mjs)"
release="target/$target/release"
out="$release/bundle/alula"
stem="Alula-$version-$platform"
workdir="$(mktemp -d)"
trap 'rm -rf -- "$workdir"' EXIT
mkdir -p "$out"

# 桌面项沿用 Winc 的，换成 Alula 的名字、命令、图标和链接协议。
desktop() {
  sed -e 's/Winc/Alula/g' -e 's/^Exec=winc/Exec=alula/' -e 's/^Icon=winc$/Icon=alula/' \
    -e 's/^StartupWMClass=winc$/StartupWMClass=alula/' \
    -e 's|x-scheme-handler/winc;|x-scheme-handler/alula;|' -e 's|winc://|alula://|g' "$1"
}

pkg="$workdir/deb"
mkdir -p "$pkg/DEBIAN" "$pkg/usr/lib/alula" "$pkg/usr/bin" "$pkg/usr/share/applications" \
  "$pkg/usr/share/icons/hicolor/256x256/apps" "$pkg/usr/share/doc/alula"
install -m755 "$release/alula" "$release/winc-pty" "$pkg/usr/lib/alula/"
ln -s ../lib/alula/alula "$pkg/usr/bin/alula"
desktop release/linux/winc.desktop > "$pkg/usr/share/applications/alula.desktop"
desktop release/linux/winc-url-handler.desktop > "$pkg/usr/share/applications/alula-url-handler.desktop"
desktop-file-validate "$pkg/usr/share/applications/alula.desktop"
desktop-file-validate "$pkg/usr/share/applications/alula-url-handler.desktop"
install -m644 "$release/bundle/icons/winc.png" "$pkg/usr/share/icons/hicolor/256x256/apps/alula.png"
install -m644 LICENSE NOTICE "$pkg/usr/share/doc/alula/"
cat > "$pkg/DEBIAN/control" <<EOF
Package: alula
Version: ${version//-/~}
Section: editors
Priority: optional
Architecture: $deb_arch
Maintainer: bitdan <bitdan@users.noreply.github.com>
Homepage: https://github.com/bitdan/Alula
Depends: libc6 (>= $GLIBC_FLOOR), libgcc-s1, fontconfig, libxkbcommon0, libxkbcommon-x11-0, libx11-6, libx11-xcb1, libxcb1, libxcursor1, libxi6, libxrandr2, libwayland-client0
Recommends: fonts-dejavu-core, poppler-utils
Description: A code editor with Claude Code and Codex built in
 A modified Winc: a native Rust editor with an agent panel for Claude Code and Codex.
EOF
dpkg-deb --root-owner-group --build "$pkg" "$out/$stem.deb"

# tar.gz：解压后直接运行 ./alula；两个程序要在同一目录。
flat="$workdir/$stem"
mkdir -p "$flat"
install -m755 "$release/alula" "$release/winc-pty" "$flat/"
cp "$pkg/usr/share/applications/alula.desktop" "$pkg/usr/share/icons/hicolor/256x256/apps/alula.png" \
  LICENSE NOTICE "$flat/"
tar -C "$workdir" -czf "$out/$stem.tar.gz" "$stem"
ls -l "$out"
