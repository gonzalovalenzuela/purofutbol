#!/bin/sh
set -eu

root=$(cd "$(dirname "$0")/../.." && pwd)
player=${1:?Indica el directorio con FFplay.}
player=$(cd "$player" && pwd)
output=${2:-$root/release/native}
mkdir -p "$output"
output=$(cd "$output" && pwd)
arch=$(uname -m)
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/native/Cargo.toml" | head -n 1)
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-11.0}"

cargo build --locked --release --manifest-path "$root/native/Cargo.toml" --bin purofutbol-native

work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
app="$work/PuroFútbol.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources/player"
cp "$root/native/target/release/purofutbol-native" "$app/Contents/MacOS/PuroFutbol"
cp "$player/ffplay" "$player/FFmpeg-LICENSE.txt" "$player/SDL2-LICENSE.txt" \
    "$app/Contents/Resources/player/"
cp "$root/LICENSE" "$root/THIRD-PARTY-NOTICES.md" "$app/Contents/Resources/"

iconset="$work/PuroFutbol.iconset"
mkdir -p "$iconset"
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" "$root/public/guide-512.png" --out "$iconset/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    [ "$double" -le 512 ] && sips -z "$double" "$double" "$root/public/guide-512.png" \
        --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
cp "$root/public/guide-512.png" "$iconset/icon_512x512@2x.png"
iconutil -c icns "$iconset" -o "$app/Contents/Resources/PuroFutbol.icns"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>PuroFútbol</string>
    <key>CFBundleDisplayName</key><string>PuroFútbol</string>
    <key>CFBundleIdentifier</key><string>cl.purofutbol.app</string>
    <key>CFBundleExecutable</key><string>PuroFutbol</string>
    <key>CFBundleIconFile</key><string>PuroFutbol</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>CFBundleDevelopmentRegion</key><string>es</string>
    <key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.sports</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSAppTransportSecurity</key>
    <dict><key>NSAllowsLocalNetworking</key><true/></dict>
</dict>
</plist>
PLIST

codesign --force --sign - "$app/Contents/Resources/player/ffplay"
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"

dmg="$output/PuroFutbol-macOS-$arch.dmg"
staging="$work/dmg"
mkdir -p "$staging"
cp -R "$app" "$staging/"
ln -s /Applications "$staging/Applications"
rm -f "$dmg"
hdiutil create -volname "PuroFútbol" -srcfolder "$staging" -ov -format UDZO "$dmg"
hdiutil verify "$dmg"
(cd "$output" && shasum -a 256 "$(basename "$dmg")" > "$(basename "$dmg").sha256")
sources="PuroFutbol-FFplay-fuentes-macos.tar"
if [ -f "$player/$sources" ]; then
    if [ "$player" != "$output" ]; then
        cp "$player/$sources" "$output/"
    fi
    (cd "$output" && shasum -a 256 "$sources" > "$sources.sha256")
fi
echo "Generado $dmg"
