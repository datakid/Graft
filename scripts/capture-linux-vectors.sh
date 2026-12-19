#!/usr/bin/env bash
set -euo pipefail
out="${1:?output directory}"
mkdir -p "$out"
out="$(cd "$out" && pwd)"
sudo apt-get update -qq
sudo apt-get install -y -qq gdisk xxd >/dev/null
work="$(mktemp -d)"

save() {
  kind="$1"
  file="$2"
  xxd -p -c 32 "$file" > "$out/$kind.hex"
  sha256sum "$file" | cut -d ' ' -f 1 > "$out/$kind.sha256"
  echo "$kind $(stat -c %s "$file") bytes sha256 $(cat "$out/$kind.sha256")"
}

img4k="$work/disk4096.img"
truncate -s 128M "$img4k"
loop="$(sudo losetup --find --show --sector-size 4096 "$img4k")"
sudo sgdisk --clear --new=1:256:+32M --typecode=1:EF00 --change-name=1:"EFI System" --new=2:0:0 --change-name=2:"Data" "$loop" > "$out/sgdisk-4096.txt"
sudo sgdisk --print "$loop" >> "$out/sgdisk-4096.txt"
sudo losetup -d "$loop"
dd if="$img4k" of="$work/header4096.bin" bs=4096 skip=1 count=1 status=none
save gpt_header_4096 "$work/header4096.bin"

img512="$work/disk512.img"
truncate -s 64M "$img512"
sgdisk --clear --new=1:2048:+16M --change-name=1:"Données Ünïcode 数据" "$img512" > "$out/sgdisk-utf16.txt"
sgdisk --print "$img512" >> "$out/sgdisk-utf16.txt"
dd if="$img512" of="$work/entry.bin" bs=1 skip=1024 count=128 status=none
save utf16_name "$work/entry.bin"

{
  echo "tool $(sgdisk --version 2>&1 | grep -i version | head -1)"
  echo "os $(. /etc/os-release && echo "$PRETTY_NAME") kernel $(uname -r)"
  echo "image $ImageOS $ImageVersion"
  echo "loop sector size 4096, image 128 MiB; plain file 512 byte sectors, image 64 MiB"
  echo "utf16 name expected: Données Ünïcode 数据"
} > "$out/provenance.txt"
