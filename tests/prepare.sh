#!/usr/bin/env bash
# Makes the files and archives the manual checks of TESTING.md work on, one
# folder per step:
#   ~/Desktop/furozip-tests/fz17/…
#
# Usage: tests/prepare.sh [--out <folder>] [step…]
#        steps: 4 5 6 6b 7 8 11 13 15 16 17 18   (default: all of them)
#
# A step's folder is made anew each time: running it again undoes what the
# checks did. Nothing outside the output folder is touched.
# FUROZIP_BIG_MB (default 100) sets the size of the large files.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(dirname "$here")"
files="$here/files"
out="$HOME/Desktop/furozip-tests"
big_mb="${FUROZIP_BIG_MB:-100}"
# for every protected archive; step 6 looks for it where it must not be
password="zq-furozip-6"
mac=""
[ "$(uname)" = Darwin ] && mac=yes

die() { echo "prepare: $*" >&2; exit 1; }

steps=""
while [ $# -gt 0 ]; do
  case "$1" in
    --out) [ $# -gt 1 ] || die "--out needs a folder"; out="$2"; shift 2 ;;
    4|5|6|6b|7|8|11|13|15|16|17|18) steps="$steps $1"; shift ;;
    *) die "unknown step '$1' (4 5 6 6b 7 8 11 13 15 16 17 18; the others need no files)" ;;
  esac
done
[ -n "$steps" ] || steps="4 5 6 6b 7 8 11 13 15 16 17 18"

# 7-Zip: the one of the repository, or of the installed app
case "$(uname -s) $(uname -m)" in
  "Darwin "*) triple=aarch64-apple-darwin ;;
  "Linux aarch64") triple=aarch64-unknown-linux-gnu ;;
  *) triple=x86_64-unknown-linux-gnu ;;
esac
sevenzip=""
for candidate in "$repo/src-tauri/binaries/7zz-$triple" \
  /Applications/Furozip.app/Contents/MacOS/7zz /usr/bin/furozip-7zz; do
  if [ -x "$candidate" ]; then sevenzip="$candidate"; break; fi
done
[ -n "$sevenzip" ] || die "no 7zz found: run scripts/fetch-7zz.sh or install Furozip"

# only ever delete inside a folder this script made
marker="$out/.made-by-prepare"
if [ -d "$out" ] && [ ! -f "$marker" ] && [ -n "$(ls -A "$out")" ]; then
  die "$out exists and was not made by this script: choose another folder with --out"
fi
mkdir -p "$out"
touch "$marker"
out="$(cd "$out" && pwd)"

# --- helpers -----------------------------------------------------------------

z() { "$sevenzip" a -bso0 -bsp0 "$@"; }

# The password goes in by stdin, asked once or twice depending on the format.
zp() { printf '%s\n%s\n' "$password" "$password" | "$sevenzip" a -bso0 -bsp0 -p "$@" >/dev/null; }

# Zeros: large, yet they take no room on the disk.
hollow() { dd if=/dev/zero of="$1" bs=1 count=0 seek="$(($2 * 1048576))" 2>/dev/null; }

# Text that compresses badly, in the slowest format to read: time to cancel.
slow_text() { head -c "$((big_mb * 1000000))" /dev/urandom | base64 > "$1"; }
slow=(-m0=PPMd -mx9 -mmt=1)

# A picture padded to a given size: viewers stop at the end of the image.
heavy_photo() {
  cp "$files/photo-1.jpg" "$1"
  head -c "$2" /dev/zero >> "$1"
}

# Not every Mac can write HEIC (virtual machines): the checks do without it.
heic_photo() {
  [ -n "$mac" ] || return 0
  sips -s format heic "$files/photo-2.jpg" --out "$1" >/dev/null 2>&1 && [ -f "$1" ] ||
    echo "  no HEIC picture: this Mac cannot write one"
}

# The way the Finder does it, on a Mac.
zip_folder() {
  if [ -n "$mac" ]; then ditto -c -k --keepParent "$1" "$2"; else z -snl "$2" "$1"; fi
}

evil_link() {
  ln -s ../../outside escape
  tar -cf evil-link.tar escape
  rm escape
}

# Été/recette.txt, a link and a picture, at the root of the archive.
vacances() {
  mkdir -p Vacances/Été
  printf 'crème brûlée\n' > Vacances/Été/recette.txt
  cp "$files/photo-4.jpg" Vacances/plage.jpg
  ln -s Été/recette.txt Vacances/lien.txt
}

# --- steps -------------------------------------------------------------------

step_4() {
  cp "$files/exemple.rar" "$files/ancien-windows.zip" .
  printf 'Pas une archive.\n' > note.txt
  mkdir -p Photos && cp "$files"/photo-*.jpg Photos/
  zip_folder Photos Photos.zip
  tar -czf Photos.tar.gz Photos
  z Photos.7z Photos
  zp -mhe=on Hidden.7z ./Photos/*
  zp -mem=AES256 Content.zip ./Photos/*
  if [ -n "$mac" ]; then
    hdiutil create -quiet -srcfolder Photos -volname Photos Photos.dmg
    hdiutil makehybrid -quiet -iso -joliet -o Photos.iso Photos
  fi
  rm -r Photos
  if command -v cargo >/dev/null; then
    (cd "$repo" && cargo run --quiet --release -p furozip-core --example gen_fixtures -- "$dir")
  else
    echo "  without cargo: 100k-nested.zip and 100k-flat.7z are not made"
  fi
}

step_5() {
  mkdir -p outside Projet/docs/sub
  echo readme > Projet/docs/readme.txt
  echo b > Projet/docs/sub/b.txt
  echo root > Projet/root.txt
  (cd Projet && z ../Projet.zip .)
  rm -r Projet
  mkdir work
  echo evil > evil.txt
  (cd work && tar -cPf ../evil-dotdot.tar ../evil.txt)
  rm -r work evil.txt
  evil_link
  slow_text big.txt
  z "${slow[@]}" Big.7z big.txt
  rm big.txt
}

step_6() {
  mkdir -p src/docs
  echo hello > src/docs/a.txt
  echo world > src/b.txt
  echo plain > plain.txt
  zp -mhe=on Hidden.7z ./src/*
  zp Content.7z ./src/*
  zp -mem=AES256 Aes.zip ./src/*
  zp -mem=ZipCrypto Weak.zip ./src/*
  z Mixed.zip plain.txt
  zp Mixed.zip ./src/b.txt
  slow_text big.txt
  zp "${slow[@]}" Slow.7z big.txt
  rm big.txt
}

step_6b() {
  mkdir -p Projet/docs/Été Projet/images Projet/code
  cp "$files"/photo-*.jpg "$files/transparent.png" Projet/images/
  heavy_photo Projet/images/trop-lourde.jpg 34000000
  heic_photo Projet/images/photo.heic
  printf '# Projet\n\nUne archive d’essai.\n' > Projet/README.md
  awk 'BEGIN { for (i = 0; i < 30000; i++) print "ligne accentuée" }' > Projet/docs/Été/notes.txt
  cp /bin/ls Projet/code/ls
  cp "$repo/src/App.tsx" Projet/code/
  z Panels.zip Projet
  zp Locked.7z Projet
}

step_7() {
  vacances
  hollow Vacances/gros.bin "$((big_mb * 2))"
  touch Vacances/.DS_Store Vacances/._gros.bin
  mkdir -p Vacances/__MACOSX
  touch Vacances/__MACOSX/._gros.bin
  printf 'un\n' > Note.txt
}

step_8() {
  mkdir -p Types/Dossier
  for f in photo.jpg film.mov chanson.mp3 rapport.pdf notes.txt lettre.docx budget.xlsx \
    slides.key App.tsx sauvegarde.zip installeur.dmg police.otf outil.exe README; do
    printf x > "Types/$f"
  done
  ln -s notes.txt Types/lien.txt
  zip_folder Types Types.zip
}

step_11() {
  mkdir -p Vues/Photos Vues/Docs
  cp "$files"/photo-*.jpg "$files/transparent.png" Vues/Photos/
  heavy_photo Vues/Photos/plus-de-8-Mo.jpg 9000000
  heic_photo Vues/Photos/photo.heic
  printf x > Vues/Photos/fausse-image.jpg
  for f in rapport.pdf notes.txt budget.xlsx "un nom de fichier vraiment très long pour voir la coupure.txt"; do
    printf x > "Vues/Docs/$f"
  done
  zip_folder Vues Vues.zip
  z -ms=on Vues.7z Vues
  zp -mhe=on Hidden.7z Vues
  zp -mem=AES256 Content.zip Vues
}

step_13() {
  mkdir -p Seul
  cp "$files"/photo-[1-4].jpg .
  z Photos.zip photo-*.jpg
  z Photos.7z photo-*.jpg
  tar -czf Photos.tar.gz photo-*.jpg
  zp -mhe=on Hidden.7z photo-*.jpg
  zp Content.7z photo-*.jpg
  mv photo-*.jpg Seul/
  z Seul.zip Seul
  rm -r Seul
  cp "$files/exemple.rar" .
  evil_link
  mkdir "À compresser" "À compresser/Album"
  cp "$files/photo-5.jpg" "À compresser/photo.jpg"
  cp "$files"/photo-[67].jpg "À compresser/Album/"
  printf 'une note\n' > "À compresser/note.txt"
}

step_15() {
  if [ -z "$mac" ]; then
    echo "  needs a Mac (ditto and extended attributes)"
    return
  fi
  mkdir Photos
  printf 'a\n' > Photos/a.txt
  xattr -w com.example.note x Photos/a.txt
  ditto -c -k --sequesterRsrc --keepParent Photos Photos.zip
  rm -r Photos
}

step_16() {
  mkdir Arrivée
  vacances
  (cd Vacances && z -snl ../Vacances.zip . && zp ../Protégée.7z .)
  rm -r Vacances
  if [ -f ../fz5/Big.7z ]; then
    cp ../fz5/Big.7z .
  else
    slow_text big.txt
    z "${slow[@]}" Big.7z big.txt
    rm big.txt
  fi
}

step_17() {
  vacances
  (
    cd Vacances
    z -snl ../Vacances.zip .
    zp -mem=AES256 ../Aes.zip .
    zp -mhe=on ../Hidden.7z .
    tar -czf ../Vacances.tar.gz .
  )
  rm -r Vacances
  cp "$files/exemple.rar" .
  mkdir -p Ajouts/Album Ajouts/Été Ajouts/racine Ajouts/avec-DS_Store
  printf 'une note\n' > Ajouts/note.txt
  printf 'la note de la racine\n' > Ajouts/racine/note.txt
  printf 'une autre recette\n' > Ajouts/recette.txt
  printf 'le nouveau dossier\n' > Ajouts/Été/nouveau.txt
  cp "$files/photo-5.jpg" Ajouts/photo.jpg
  cp "$files"/photo-[67].jpg Ajouts/Album/
  touch Ajouts/avec-DS_Store/.DS_Store
  printf 'visible\n' > Ajouts/avec-DS_Store/visible.txt
  head -c "$((big_mb * 2000000))" /dev/urandom > Ajouts/gros.bin
}

step_18() {
  mkdir -p src/docs/annexes src/images
  printf 'lisez-moi\n' > src/LISEZMOI.txt
  printf 'le rapport\n' > src/docs/rapport.txt
  printf 'une annexe\n' > src/docs/annexes/a.txt
  cp "$files/photo-1.jpg" src/photo.jpg
  cp "$files"/photo-[2-4].jpg src/images/
  (
    cd src
    z ../Projet.zip .
    z ../Projet.7z .
    zp ../Aes.7z .
    # « ./ » before every path, as most TARs have
    tar -cf ../Projet.tar .
    tar -czf ../Projet.tar.gz .
    printf 'ajouté par un autre\n' > docs/nouveau.txt
    z ../Autre.zip .
  )
  rm -r src
  printf 'à coller\n' > "à coller.txt"
}

run_step() {
  dir="$out/fz$1"
  echo "Step $1: $dir"
  rm -rf "$dir"
  mkdir -p "$dir"
  cd "$dir"
  "step_$1"
}

# side by side: the slow archives take one core each. Step 16 comes last, it
# borrows one from step 5.
pids="" last=""
for step in $steps; do
  if [ "$step" = 16 ]; then last=yes; continue; fi
  (run_step "$step") &
  pids="$pids $!"
done
failed=""
for pid in $pids; do wait "$pid" || failed=yes; done
[ -z "$failed" ] || die "a step failed, see above"
[ -z "$last" ] || (run_step 16)
echo "Ready. Password of the protected archives: $password"
