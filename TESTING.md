# Manual checks

Automated tests cover what can be scripted (`cargo test --workspace`). This list
holds what needs a person, a real Mac, a Linux desktop or another machine. It
grows with each development step; every acceptance criterion ends up either here
or in a test.

## Step 1: engine validation (macOS, Apple Silicon)

- [ ] `scripts/fetch-7zz.sh` downloads 7-Zip 26.06, verifies both digests and
      installs `src-tauri/binaries/7zz-aarch64-apple-darwin`. A second run says
      "already installed and verified".
- [ ] Corrupt the cached archive (`.cache/7zz/*.tar.xz`, append a byte) and delete the
      installed binary: the script re-downloads; with a wrong `archive_sha256` in
      `sidecar/7zz.toml` it stops with "archive digest mismatch".
- [ ] `cargo test -p furozip-core -- --nocapture` passes, including
      `minimum_macos_is_compatible` (macOS only).
- [ ] In the output, note for docs/engine.md:
      the legacy CP850 line of `zip_with_legacy_code_page_names`,
      the `banner without locale` line, and the `SIGTERM:` line.
- [ ] `codesign -dv src-tauri/binaries/7zz-aarch64-apple-darwin` shows who signed the vendor binary.

Last run: 2026-12-17, Apple Silicon, macOS, Rust 1.100: all tests pass; vendor binary
signed ad hoc (linker-signed, no team). Results in docs/engine.md.

## Step 2: Rust core (macOS)

- [ ] `cargo test -p furozip-core` passes.
- [ ] `cargo test --release -p furozip-core --test core_perf -- --nocapture`: the
      "core: parse + tree + sorted first page" line stays under 500 ms; note the
      "7zz + core, 100k-entry ZIP" time.
- [ ] `cargo run -p furozip-core --example browse -- <archive>` on your own
      archives: ZIP, 7z, TAR.GZ, RAR, ISO, DMG. The format, sizes, dates and
      accented names look right; `--dir a/b`, `--find`, `--sort size --desc` work.
- [ ] A 7z with hidden names: without `--password-stdin` it says the names are
      hidden; `printf '%s\n' 'pw' | … --password-stdin` lists it; a wrong password
      prints `wrongPasswordOrCorrupt`.
- [ ] A ZIP made with the macOS Finder ("Compress") and an old Windows ZIP with
      accents: names readable, no `__MACOSX` surprise in the counts.

## Step 3: window, themes, languages, About (macOS)

- [ ] `npm install && npm run tauri dev` opens one Furozip window: icon, "Aucune archive
      ouverte" (or English on an English system), a short settle animation.
- [ ] Présentation › Apparence: Claire / Sombre switch at once; "Utiliser le réglage du
      système" follows System Settings › Appearance live.
- [ ] Présentation › Langue: English / Français switch the window and the menu bar at
      once; "Langue du système" goes back to the system language.
- [ ] Quit and relaunch: appearance and language are kept.
- [ ] Furozip › À propos: version, "7-Zip 26.06", both licenses unfold; Escape, the
      Close button and Tab / Shift-Tab work without the mouse.
- [ ] System Settings › Accessibility › Display › Reduce motion: the animations become
      plain fades.
- [ ] While the app runs, `ls -ld "$TMPDIR/io.github.mrbiggleux.furozip"` shows `drwx------`;
      a file dropped there is gone after Cmd-Q, and after a relaunch following
      `kill -9` of the app.
- [ ] Web Inspector (right click › Inspect Element in dev): no CSP error in the console.

Last run: 2026-12-17, Apple Silicon, macOS, Node 26, Rust 1.100: window and welcome
text, appearance and language (system and overridden), both kept after a relaunch,
About with both licenses, no console error: OK. Icon: the knot did not stand out and
the drawing sat low; redrawn (knot outlined and lighter, content centred).
Then: About fully usable with the keyboard (Esc, Tab, Shift-Tab, Enter/Space on a
license), Reduce motion fine, private folder `drwx------` while running, emptied by
Cmd-Q (marker file gone) and at the next launch after the process was killed.

## Step 4: opening and browsing (macOS)

Make the test archives once:
`cargo run --release -p furozip-core --example gen_fixtures -- ~/Desktop/furozip-fixtures`
(`100k-nested.zip`: 100 folders of 1 000 files; `100k-flat.7z`: 100 000 files in one folder).

- [ ] Fichier › Ouvrir… (⌘O) and the welcome button show the open panel; Cancel does
      nothing.
- [ ] `100k-flat.7z`: from the click on Open to the first rows, under 2 s. Scrolling
      is smooth; dragging the scroll bar to the middle shows rows within a blink.
- [ ] Sorting: click Name, Size, Packed, Modified; again to reverse. Folders stay first.
- [ ] `100k-nested.zip`: enter a folder (double-click, Enter, ⌘↓), go back up (⌘↑,
      Backspace, the breadcrumb). The status bar counts items and selection.
- [ ] Keyboard only: ↑ ↓, Shift-↑ ↓, Home, End, Page Up/Down, ⌘A, Escape, ⌘F then
      typing, Escape in the search field, Tab between toolbar and list.
- [ ] Search "0999 ete" at the root: 100 results with the Dossier column, accents and
      case ignored; inside a folder, only that folder is searched.
- [ ] Drag an archive over the window: the « Déposez pour ouvrir » frame; dropping opens
      it. Dropping a non-archive shows « Impossible d’ouvrir … » with a reason.
- [ ] Open another archive while one is shown: it replaces it.
- [ ] Your own archives: ZIP from the Finder, old Windows ZIP with accents, 7z, RAR,
      TAR.GZ, ISO, DMG. Names, sizes and dates match what the Finder or 7-Zip show.
- [ ] A 7z with hidden names shows « … est protégée »; a ZIP with a password but
      visible names opens, with a lock on encrypted files.
- [ ] Double-click in the Finder (needs a bundle: `npx tauri build --debug --bundles app`,
      then the app in `target/debug/bundle/macos`): Open With lists Furozip for .zip,
      .7z, .rar, .tar.gz…; for .dmg and .iso it is offered but never the default.

## Step 5: extraction (macOS)

Archives for these checks, made in an empty folder with a sibling `outside/` folder that
must stay empty:

```bash
mkdir -p ~/Desktop/fz5/outside && cd ~/Desktop/fz5
mkdir -p Projet/docs/sub && echo readme > Projet/docs/readme.txt && echo b > Projet/docs/sub/b.txt && echo root > Projet/root.txt
(cd Projet && zip -qr ../Projet.zip .)          # several items at the root
echo evil > ../evil.txt && tar -cPf evil-dotdot.tar ../evil.txt && rm ../evil.txt
ln -s ../../outside escape && tar -cf evil-link.tar escape && rm escape
head -c 100000000 /dev/urandom | base64 > big.txt
~/Repositories/furozip/src-tauri/binaries/7zz-aarch64-apple-darwin a -m0=PPMd -mx9 -mmt=1 Big.7z big.txt && rm big.txt
```

- [ ] `Projet.zip`, Extract (no selection) → the « Extraire vers » panel opens in the
      archive's folder; the result is a folder `Projet` holding `docs/` and `root.txt`.
      The card says « 3 fichiers extraits »; « Afficher dans le Finder » selects `Projet`.
- [ ] Same again into the same folder: the conflict dialog names `root.txt`, shows both
      sizes and dates. Keep Both → `root 2.txt`; Skip → the old file stays; Replace →
      overwritten. « Appliquer à tous » asks no more. Escape or Stop: nothing new written.
- [ ] A file named `Projet` already in the destination → the folder is `Projet 2`.
- [ ] Select `docs/sub/b.txt` from inside `docs` (⌘E, or Extract): only `sub/b.txt` is
      written, relative to the folder shown. ⇧⌘E extracts everything whatever the
      selection. Both are in the Fichier menu; ⌘O is back there too.
- [ ] Double-click `root.txt`: it opens read-only in TextEdit (saving asks for a copy).
      Its copy lives in the private temp folder, which is empty after ⌘Q.
- [ ] `Big.7z`: progress moves, the current name shows; Cancel → « Extraction annulée »,
      and `ls -A` in the destination shows no `.furozip-*` and no partial file.
- [ ] Crash: start `Big.7z` again, then `pkill -9 furozip`. A `.furozip-*` folder is left
      in the destination; it is gone after the next launch.
- [ ] `evil-dotdot.tar` and `evil-link.tar`: the Extract button is disabled and the
      unsafe-entries banner shows; `outside/` and the folder above stay empty.
- [ ] Quarantine: download any ZIP with Safari, extract it, then
      `xattr -p com.apple.quarantine <extracted file>` prints the same value as on the
      archive. An archive made locally has no attribute, and neither do its files.
- [ ] Free space: `hdiutil create -size 10m -fs APFS -volname Tiny ~/Desktop/tiny.dmg`,
      open it, extract `Big.7z` onto `/Volumes/Tiny` → « Espace libre insuffisant » with
      both sizes, nothing written.
- [ ] Keyboard: Tab reaches Extract; in the conflict dialog, Return replaces, Tab moves
      between buttons, Escape stops. The card's buttons are reachable too.

## Step 6: protected archives (macOS)

Archives for these checks; the password is typed at 7zz's prompt, never on the command
line:

```bash
alias 7zz=~/Repositories/furozip/src-tauri/binaries/7zz-aarch64-apple-darwin
mkdir -p ~/Desktop/fz6/src/docs && cd ~/Desktop/fz6
echo hello > src/docs/a.txt && echo world > src/b.txt && echo plain > plain.txt
7zz a -p -mhe=on Hidden.7z ./src/*           # names hidden
7zz a -p Content.7z ./src/*                  # names visible, content encrypted
7zz a -p -mem=AES256 Aes.zip ./src/*         # ZIP AES-256
7zz a -p Weak.zip ./src/*                    # ZIP ZipCrypto
7zz a Mixed.zip plain.txt && 7zz a -p Mixed.zip ./src/b.txt   # one plain, one encrypted
head -c 100000000 /dev/urandom | base64 > big.txt
7zz a -p -m0=PPMd -mx9 -mmt=1 Slow.7z big.txt && rm big.txt    # use zq-furozip-6
```

- [ ] `Hidden.7z`: « … est protégée », the field has the focus, no name is visible anywhere
      (window, title, status bar). A wrong password: « Mot de passe incorrect ou archive
      abîmée », the form shakes (a fade with « Réduire les animations »), the field is empty
      and focused again. The right one opens it, without reopening the file.
- [ ] Caps Lock on: « Le verrouillage des majuscules est activé » under the field.
- [ ] `Hidden.7z` open: Extract, then double-click a file: no second password prompt.
- [ ] `Content.7z` and `Aes.zip`: they open at once, with a lock on encrypted files. Extract
      → « Mot de passe requis » before the folder panel. Wrong password: the error, the
      dialog stays; Cancel or Escape: nothing happens. Right password → the folder panel,
      then the files. A second extraction asks nothing.
- [ ] Double-click an encrypted file in a fresh `Aes.zip`: the dialog says « Ce fichier est
      chiffré », then the file opens.
- [ ] `Weak.zip`: the « Chiffrement faible » badge in the toolbar; its tooltip suggests 7z or
      ZIP AES-256. `Aes.zip` and `Content.7z` show no badge.
- [ ] `Mixed.zip`: extracting `plain.txt` alone asks nothing; extracting all asks.
- [ ] Another archive opened while the dialog is open (drop it): the dialog closes.
- [ ] The password goes nowhere. While `Slow.7z` extracts: `ps -axww -o args | grep 7zz`
      shows no password. Afterwards:
      `log show --last 10m --predicate 'process CONTAINS "furozip"' | grep zq-furozip` → nothing;
      `grep -rl zq-furozip ~/Library/Caches ~/Library/WebKit ~/Library/Application\ Support \
      ~/Library/Saved\ Application\ State "$TMPDIR" 2>/dev/null` → nothing.
- [ ] After ⌘Q, reopen `Hidden.7z`: the password is asked again.

## Step 6 bis: panels (macOS)

A sample with images, text and folders, and the same encrypted:

```bash
alias 7zz=~/Repositories/furozip/src-tauri/binaries/7zz-aarch64-apple-darwin
mkdir -p ~/Desktop/fz6b/Projet/{docs/Été,images,code} && cd ~/Desktop/fz6b
cp /System/Library/Desktop\ Pictures/*.heic Projet/images/ 2>/dev/null; sips -s format png \
  /System/Library/CoreServices/CoreTypes.bundle/Contents/Resources/GenericFolderIcon.icns \
  --out Projet/images/folder.png >/dev/null
printf '# Projet\n\nUne archive d’essai.\n' > Projet/README.md
yes 'ligne accentuée' | head -n 30000 > Projet/docs/Été/notes.txt
cp /bin/ls Projet/code/ls && cp ~/Repositories/furozip/src/App.tsx Projet/code/
7zz a Panels.zip Projet && 7zz a -p Locked.7z Projet
```

- [ ] `Panels.zip`: three panels. Left, the folder tree with the archive at the top; right,
      the inspector describes the archive (« Archive ZIP », contents, size, compressed).
- [ ] The tree: a click on a triangle expands a folder without opening it; a click on a
      name opens it. Opening a folder from the list or the breadcrumb expands the tree
      down to it and highlights it. A folder without subfolders has no triangle.
- [ ] The tree from the keyboard (click it or Tab to it): ↑ ↓, → expands then goes to the
      first child, ← collapses then goes to the parent, Home / End, Return opens.
- [ ] Select `folder.png`: its preview and « N × N pixels »; a `.heic` wallpaper too (one
      over 32 MB says « Trop volumineux pour un aperçu (plus de 33,6 Mo) »). Hold ↓
      through `images`: the previews follow without piling up.
- [ ] `README.md` and `App.tsx`: text preview, selectable and copyable. `notes.txt`: the
      beginning, then « Seul le début du fichier est affiché ». `code/ls`: no preview.
- [ ] A file: kind, size, compressed with its share, date, method, CRC-32, permissions
      (`rwxr-xr-x (755)` for `ls`). A folder: its contents at every depth.
- [ ] ⌘A in a folder: « N éléments sélectionnés », with contents and total size.
- [ ] `Locked.7z`: a file shows « Ce fichier est chiffré » and a button. A wrong password:
      the message, the form stays. The right one: the preview appears; extracting then asks
      nothing.
- [ ] Toolbar buttons and Présentation › Afficher la barre latérale (⌃⌘S) / Afficher
      l’inspecteur (⌥⌘I): each hides and shows its panel, and the menu check marks follow.
- [ ] Drag each separator: the list follows the pointer. Double-click: back to the default
      width. From the keyboard: Tab to a separator, ← → by 16 px, Return resets.
- [ ] Quit and reopen: panels and widths are as they were.
- [ ] Make the list narrow (wide panels, small window): « Compressé » and « Modifié »
      disappear from the list, nothing overlaps.
- [ ] Dark theme and English: the panels follow. « Réduire les animations »: panels fade in
      instead of sliding.

## Step 7: creating archives (macOS)

A folder with accented names, Finder litter and a link:

```bash
mkdir -p ~/Desktop/fz7/Vacances/Été && cd ~/Desktop/fz7
printf 'crème brûlée\n' > Vacances/Été/recette.txt
cp /System/Library/CoreServices/CoreTypes.bundle/Contents/Resources/GenericFolderIcon.icns Vacances/
mkfile -n 200m Vacances/gros.bin
touch Vacances/.DS_Store Vacances/._gros.bin
mkdir -p Vacances/__MACOSX && touch Vacances/__MACOSX/._gros.bin
ln -s Été/recette.txt Vacances/lien.txt
printf 'un\n' > Note.txt
```

- [ ] Fichier › Nouvelle archive… (⌘N): the panel lets you choose files **and** folders.
      Choose `Vacances`: the form opens, named « Vacances », to be saved in « fz7 », ZIP.
      The name is selected; typing replaces it.
- [ ] The toolbar button and the welcome screen's « Créer une archive… » open the same panel.
- [ ] Each format adds its extension next to the name; TAR greys out « Compression ».
- [ ] Create a ZIP: a card shows the progress and the file being added (a name, never a
      path), then « « Vacances.zip » créée » with its size. « Afficher dans le Finder »
      selects it; « Ouvrir » opens it in Furozip: no `.DS_Store`, no `._gros.bin`, no
      `__MACOSX` (even with Présentation › Afficher les fichiers macOS), `Été` and
      `recette.txt` spelled right, `lien.txt` a link.
- [ ] Create again: « Vacances 2.zip », the first one untouched.
- [ ] Untick « Exclure les fichiers macOS »: `.DS_Store`, `._gros.bin` and `__MACOSX` are
      in the archive (Présentation › Afficher les fichiers macOS to see them).
- [ ] 7z with a password: two fields; « Créer » stays off until both match, « Les deux mots
      de passe diffèrent » when they do not. « Masquer aussi les noms » is ticked. Opening
      the result asks for the password before listing anything; « Chiffrement faible » is
      not shown.
- [ ] ZIP with a password: the warning that names stay visible; « café » refused with the
      ASCII message. The result lists its names, extracting asks for the password.
- [ ] TAR (any): « Protéger » is greyed out, « Passer en 7z » switches to 7z with the
      fields open.
- [ ] Cancel a 200 MB `.tar.xz` at maximum level halfway: « Création annulée », nothing
      left in `fz7` (no `Vacances.tar.xz`, no hidden staging folder).
- [ ] « Changer… »: a folder panel; the form shows the new folder's name, the archive lands
      there.
- [ ] Drag `Note.txt` over the window: two zones, « Ouvrir » and « Compresser dans une
      nouvelle archive », the one under the pointer lights up. Drop right: the form. Drop
      left: Furozip tries to open it (and says it is not an archive).
- [ ] Drag `Vacances` or two files: one zone, « Compresser… ». Drop: the form lists them.
- [ ] Choose `Note.txt`, delete it in the Finder, then « Créer »: « Ces éléments n’ont pas
      pu être lus : Note.txt. Aucune archive n’a été écrite. », the form stays open.
- [ ] `chmod 000 Vacances/Été/recette.txt`, create: the job fails naming `recette.txt`; no
      archive is left. (`chmod 644` afterwards.)
- [ ] The whole form from the keyboard: Tab through it, ← → between formats, Space ticks,
      Return creates, Escape closes.
- [ ] Copy `Vacances.zip` and the 7z to a Windows PC: 7-Zip opens both, accented names
      intact; the 7z asks for the password before showing names.
- [ ] Dark theme and English; « Réduire les animations »: the form fades in, the password
      fields appear without sliding.

## Step 8: furoshiki, file types and polish (macOS)

A sample with one file of each kind:

```bash
mkdir -p ~/Desktop/fz8/Types/Dossier && cd ~/Desktop/fz8/Types
for f in photo.jpg film.mov chanson.mp3 rapport.pdf notes.txt lettre.docx budget.xlsx \
  slides.key App.tsx sauvegarde.zip installeur.dmg police.otf outil.exe README; do printf x > "$f"; done
ln -s notes.txt lien.txt && cd .. && ditto -c -k --keepParent Types Types.zip
```

- [ ] `Types.zip`: each file has its coloured icon (image green, video purple, audio pink,
      PDF red, text grey-blue, document blue, spreadsheet green, slides orange, code indigo,
      archive amber, disk image grey, font teal, program slate); `README` the plain page;
      `lien.txt` the link arrow. The inspector shows the same icon in large, and the
      archive itself with the archive icon.
- [ ] Select a row with the list focused: its icon turns white with the text. Dark theme:
      the colours stay readable.
- [ ] Open a large archive (a few hundred MB): while it is read, the tied bundle breathes
      under « Lecture de … ». Then the bundle unties, its four corners open, the contents
      appear, the cloth fades and the list is there (about 0.8 s). Clicking or typing
      during the animation already works on the list.
- [ ] Every opening unfolds once: from the panel, a drop, the Finder, after a password,
      and from « Ouvrir » on a creation card.
- [ ] Create an archive: the progress card shows the small bundle breathing; the
      « créée » card ties it (corners fold, then the knot).
- [ ] Réglages Système › Accessibilité › Affichage › Réduire les animations: the bundle
      stays tied and still, opening is a plain fade, the creation form fades in, the
      password fields appear without sliding, the drop zones do not grow.
- [ ] Focus comes back: open À propos (from the menu) with the list focused, close it with
      Escape: the list has the focus again. Same for the creation form (Escape or
      « Annuler »), the password dialog and the conflict dialog.
- [ ] A whole session without the mouse: ⌘O, arrows in the list, Return opens a folder,
      ⌘↑ goes up, ⌘E extracts, ⌘N creates (Tab through the form, Return), ⌘Q.
- [ ] VoiceOver (⌘F5) on the list, the inspector, the creation form and a job card: every
      control is announced with its name; the animations are not announced.

## Step 9: signed and notarized release (macOS)

Needs the secrets and a pre-release tag: see `docs/release.md`. The run in the
Actions tab must be green; its « Verify signatures and notarization » step lists
the authority, team and timestamp of `furozip` and `7zz`.

Gatekeeper only checks files that carry the quarantine attribute, so the disk
image must come from a browser:

- [ ] On your account, download the disk image from the draft release with Safari,
      then check the attribute and the checksum (it must match `SHA256SUMS.txt`):

      ```bash
      xattr -p com.apple.quarantine ~/Downloads/Furozip_*_aarch64.dmg
      ```

      ```bash
      shasum -a 256 ~/Downloads/Furozip_*_aarch64.dmg
      ```

      Copy it with the Finder to `/Users/Shared` (the attribute follows).
- [ ] Réglages Système › Utilisateurs et groupes: add a standard account and log in.
      Open the disk image from `/Users/Shared`: it mounts without any alert. Drag
      Furozip to Applications.
- [ ] First launch: the only question is the usual « Furozip est une app téléchargée
      depuis Internet. Voulez-vous vraiment l'ouvrir ? », naming Apple as having
      checked it. No « impossible de vérifier le développeur », no trip to
      Confidentialité et sécurité.
- [ ] In Terminal on that account:

      ```bash
      spctl --assess --type execute --verbose=2 /Applications/Furozip.app
      ```

      says `accepted` and `source=Notarized Developer ID`;

      ```bash
      xcrun stapler validate /Applications/Furozip.app
      ```

      says `The validate action worked!`;

      ```bash
      codesign --display --verbose=2 /Applications/Furozip.app/Contents/MacOS/7zz
      ```

      shows `flags=0x10000(runtime)`, `Authority=Developer ID Application: …` and the
      same `TeamIdentifier` as the app.
- [ ] The app works under the hardened runtime: À propos shows 7-Zip 26.06; open a ZIP,
      a protected 7z (password, then preview an image), extract all (the files carry
      `com.apple.quarantine`), create a 7z with a password and open it from its card.
- [ ] The Finder: double-click a `.zip` and a `.7z`: they open in Furozip. Drop an
      archive on the window.
- [ ] Wi-Fi off, on a second fresh account if you have one: the first launch is
      accepted all the same (the ticket is stapled).
- [ ] Back on your account, delete the test account (Utilisateurs et groupes › « − »).

## Step 10: toolbar and palettes (macOS)

- [ ] Open an archive. The toolbar shows each command with its name: « Barre latérale »,
      « Ouvrir », « Créer », « Tout extraire » (« Extraire la sélection » once a row is
      selected), then the search field and « Inspecteur ». The icons share the palette's
      colour; the names keep the text colour. The tooltips still give the shortcuts.
- [ ] The path (« Projet.zip › docs ») and the « Chiffrement faible » badge sit on a second
      row under the toolbar.
- [ ] Hide the side bar and the inspector: their buttons lose their tinted background.
- [ ] Narrow the window below about 760 px: only the icons remain, nothing overlaps;
      VoiceOver still reads each name.
- [ ] Présentation › Thème: Ai (indigo, the default), Sakura, Matcha, Kaki, Fuji, Sumi.
      Each changes at once the accent (buttons, selection, folders, toolbar icons, focus
      rings), the paper tint and the furoshiki's cloth (open a large archive to see it).
      The check mark follows. Try each in Claire and Sombre: text stays readable, the
      selected row with the list focused stays white on colour.
- [ ] Quit and reopen: the theme is kept.

## Step 11: view modes (macOS)

A sample with images, other files and a long name:

```bash
mkdir -p ~/Desktop/fz11/Vues/Photos ~/Desktop/fz11/Vues/Docs && cd ~/Desktop/fz11/Vues
printf x > Photos/fausse-image.jpg
for f in rapport.pdf notes.txt budget.xlsx "un nom de fichier vraiment très long pour voir la coupure.txt"; do printf x > "Docs/$f"; done
cd .. && ditto -c -k --keepParent Vues Vues.zip && 7zz a -ms=on Vues.7z Vues >/dev/null
```

Before the last line, copy a dozen of your own photos (JPEG, PNG, HEIC, one over 8 MB) into
`Photos`. `7zz` is any 7-Zip; `target/debug/bundle/macos/Furozip.app/Contents/MacOS/7zz` works.

- [ ] The path bar shows « Détails · Liste · Compacte · Grille » on the right; the current one
      is raised. The View menu has the same four, with ⌘1 to ⌘4 and a check mark.
- [ ] Détails: as before. Liste: one column, the name only, sortable by name. Compacte: small
      icons and names in as many columns as fit; resize the window or a panel and the columns
      follow. Grille: large icons, names on up to two lines (the long name ends with « … »).
- [ ] Grille, in `Photos`: each image shows its thumbnail after a moment, the rest keep their
      icon; `fausse-image.jpg` and the photo over 8 MB keep the image icon (the inspector still
      previews the big one). A transparent PNG shows on a checkerboard.
- [ ] The same in `Vues.7z` (one solid block): thumbnails come, a bit more slowly. Go to another
      folder while they load: the app stays responsive, and `ps -ax | grep 7zz` shows none
      left a few seconds later.
- [ ] A protected archive with hidden names, after the password: thumbnails appear. An archive
      whose files are encrypted but names visible, before any password: icons only, with a
      lock; after « Extraire » asked for the password, reopening the folder shows them.
- [ ] Keyboard in Compacte and Grille: ← → move by one, ↑ ↓ by a line, ⇧ extends, ⌘A, Return
      opens, ⌘↑ goes up, Escape clears. A click between the tiles clears the selection.
- [ ] The selection and the inspector survive a change of view mode; ⌘E extracts it.
- [ ] Search in Grille: results show as tiles; the tooltip gives each one's folder.
- [ ] Quit and reopen: the view mode is kept.
- [ ] Nothing is written: `ls "$TMPDIR"` and the private folder stay as they were while
      thumbnails load (the bytes go from 7zz to memory, then to WebKit).

## Step 12: updates (macOS)

Needs two published releases with the updater, say 0.2.0 and 0.2.1 (a
pre-release is never offered: see `docs/release.md`). Install 0.2.0 in
Applications from its disk image.

- [ ] Furozip menu: « Rechercher les mises à jour… » and, checked,
      « Rechercher automatiquement les mises à jour ».
- [ ] Before 0.2.1 is published: « Rechercher les mises à jour… » shows « Furozip est à
      jour » in the corner card, which goes away by itself after a few seconds.
- [ ] Publish 0.2.1, relaunch 0.2.0 and wait five seconds: the card rises from the
      corner, « Furozip 0.2.1 est disponible », the cloth breathing. « Nouveautés » opens
      the release page in the browser. « Plus tard » puts it away; the menu brings it back.
- [ ] « Installer »: the progress bar fills, then « Furozip 0.2.1 est installé » as the
      cloth ties itself. Start an extraction meanwhile: the update card waits behind
      the job card, then « Redémarrer » stays disabled until the extraction ends.
- [ ] « Redémarrer »: the app quits and comes back; À propos says 0.2.1. No Gatekeeper
      question, and `spctl --assess --type execute --verbose=2 /Applications/Furozip.app`
      still says `source=Notarized Developer ID`.
- [ ] Wi-Fi off: launching says nothing; « Rechercher les mises à jour… » says the check
      failed, with the reason in small print.
- [ ] Uncheck « Rechercher automatiquement… », quit and relaunch with 0.2.1 published on
      an older copy: no card appears; the menu still checks on demand.
- [ ] Open 0.2.0 straight from its mounted disk image and install: the card says to move
      Furozip to Applications first.
- [ ] Réduire les animations: the card only fades in.

## Step 13: Finder services (macOS)

macOS registers the services of an app in Applications. After installing a new
build, refresh the list, then relaunch the Finder, which otherwise keeps its
right-click menu until the next login:

```bash
/System/Library/CoreServices/pbs -update
```

```bash
killall Finder
```

`pbs -dump | grep -A12 furozip` shows what macOS registered: the three services,
with their names in the system's language.

- [ ] Right-click a few files and a folder in the Finder › Services (or « Actions
      rapides » › « Personnaliser… » if the submenu is hidden): « Compresser avec
      Furozip ». Furozip comes to the front with the creation form, the selection
      listed, the archive to be saved next to it. Same with Furozip not running.
- [ ] On a `.zip` holding several files: « Extraire ici avec Furozip ». A folder named
      after the archive appears next to it (« Photos 2 » if « Photos » exists) with
      the files; the job card shows the progress.
- [ ] On a `.zip` holding a single folder: the folder appears next to the archive, not
      inside another one. Extract it again: the conflict dialog asks.
- [ ] On a `.7z`, a `.rar` and a `.tar.gz`: the two « Extraire » services are there too.
      (If one is missing, its type is unknown to macOS: note which.)
- [ ] « Extraire avec Furozip… » asks where with the folder panel.
- [ ] A 7z with hidden names: the window asks for the password, then extracts.
      Content-only encryption: the password dialog appears, then it extracts.
- [ ] An archive with an unsafe entry: it opens with the warning, nothing extracted.
- [ ] System language in English, then French: the service names follow.
- [ ] Réglages Système › Clavier › Raccourcis clavier › Services › Fichiers et dossiers:
      the three Furozip services are listed and checked.

## Step 14: Linux packages (x86-64 and ARM64)

On a fresh Ubuntu 22.04 or 24.04 (a virtual machine is fine; an ARM64 one, or a
Raspberry Pi 5 with a 64-bit system, for the ARM64 packages), with the files of
a draft release or of a CI run's « Artifacts ».

- [ ] `sudo apt install ./Furozip_<version>_amd64.deb`: it pulls WebKitGTK in.
      Furozip appears in the applications, with its icon. `which 7zz` finds
      nothing (or the distribution's own), `/usr/bin/furozip-7zz` exists.
- [ ] With the distribution's `7zip` package installed too: both install side by side.
- [ ] Files: right-click a `.zip`, a `.7z` and a `.tar.gz` › « Ouvrir avec une autre
      application »: Furozip is listed. Open one: it shows its contents.
- [ ] With Furozip open, double-click another archive in Files: the same window
      opens it, no second window.
- [ ] Steps 4 to 7 in short: browse, preview, extract a selection, extract with a
      password, create a 7z with a password; accented names intact.
- [ ] Light and dark themes follow the system (GNOME › Apparence).
- [ ] Quit: `~/.cache` and `/tmp` hold nothing of Furozip's.
- [ ] Fedora 40 or later: `sudo dnf install ./Furozip-<version>-1.x86_64.rpm`, then the
      first three checks.
- [ ] AppImage: `chmod +x Furozip_<version>_amd64.AppImage` and run it, on a system
      without the `.deb`. It opens archives given on the command line.
- [ ] Updates (once a later version is published): the AppImage offers it,
      downloads, restarts as the new version, in place. The `.deb` offers it, asks
      for the password (pkexec), restarts as the new version. A copy run with
      `cargo run` or from `target/release` says it cannot update itself.
- [ ] Same checks with the ARM64 packages (`_arm64.deb`, `_aarch64.AppImage`,
      `.aarch64.rpm`).

## Step 15: macOS files (macOS)

A ZIP as the Finder writes it, with its `__MACOSX` folder:

```bash
mkdir -p ~/Desktop/fz15 && cd ~/Desktop/fz15
mkdir Photos && printf 'a\n' > Photos/a.txt && xattr -w com.example.note x Photos/a.txt
ditto -c -k --sequesterRsrc --keepParent Photos Photos.zip
rm -r Photos && zipinfo -1 Photos.zip
```

`zipinfo` lists `__MACOSX/Photos/._a.txt` next to `Photos/a.txt`.

- [ ] Open `Photos.zip`: only `Photos` at the root, `a.txt` inside; the sidebar has no
      `__MACOSX`; searching « a.txt » finds one item.
- [ ] Présentation › Afficher les fichiers macOS (⇧⌘.): `__MACOSX` appears in the list and
      the sidebar, search finds `._a.txt` too; the menu item is checked. Again: hidden.
- [ ] Go into `__MACOSX/Photos`, then hide the macOS files: the list goes back to the
      archive's root.
- [ ] Hidden, « Extraire ici »: `Photos/a.txt` lands next to the archive, no `__MACOSX`,
      no folder around it.
- [ ] Shown, « Extraire ici »: a « Photos 2 » folder holds `Photos` and `__MACOSX`, with
      no third « Photos » folder in between.
- [ ] Quit and relaunch: the choice is kept.

## Step 16: dragging to the Finder (macOS)

Use `fz7/Vacances.zip` from step 7 (`Été/recette.txt`, `gros.bin`, `lien.txt`…) and
a Finder window on an empty folder, `~/Desktop/fz16`.

- [ ] Drag `recette.txt` from the list to `fz16`: its icon follows the pointer; on the
      drop, a job card « Extraction vers « fz16 » » and the file appears, identical to
      the original. The card has no « Afficher dans le Finder ».
- [ ] Drag the folder `Été`: the folder lands with its content.
- [ ] Select three rows (⌘-click), press one of them and drag: the three land. Press a
      selected row and release without moving: only that row stays selected.
- [ ] `gros.bin` (200 MB): the Finder waits for it; the card shows the progress;
      « Annuler » leaves nothing in `fz16`.
- [ ] Drag `recette.txt` again onto `fz16`: Furozip asks about the conflict.
- [ ] Drop on the Desktop, on a folder in the Finder's sidebar, in a Mail message: the
      files arrive. Drop back on Furozip's own window or press Escape mid-drag:
      nothing happens, the icons fly back, the window still responds to clicks.
- [ ] Search « recette », drag the result: `Été/recette.txt` lands, in its folder (as
      « Extraire la sélection » does from a search).
- [ ] Tiles views (⌘3, ⌘4): the same drags work.
- [ ] An archive downloaded with Safari: the dragged file is quarantined
      (`xattr -p com.apple.quarantine`).
- [ ] A 7z with encrypted content, password not given yet: the drag asks for the
      password, then a new drag extracts.

## Step 17: empty archives and adding files (macOS)

Use `fz7/Vacances.zip` from step 7, a copy of it as `fz17/Vacances.zip`, and a few
files on the Desktop: `note.txt`, `photo.jpg`, a folder `Album` with two files in it.

- [ ] Fichier › Nouvelle archive vide… (⌥⌘N), with nothing open: the form proposes
      « Nouvelle archive » on the Desktop, ZIP, 7z or TAR only, no level and no
      password. « Créer »: the archive opens at once, empty, without the unwrapping.
- [ ] The same from the welcome screen's third button, and with an archive open: the
      form proposes that archive's folder.
- [ ] In the empty archive, drag `note.txt` from the Finder: three zones « Ouvrir »,
      « Ajouter dans ce dossier », « Compresser… »; drop on the middle one. A card
      « Ajout dans « Nouvelle archive.zip » », then the list shows `note.txt`, and
      « 1 élément ajouté… ». No « Afficher dans le Finder ».
- [ ] Drag two files: two zones only (« Ajouter », « Compresser »).
- [ ] Open `fz17/Vacances.zip`, go into `Été`, toolbar « Ajouter » (⇧⌘A): choose
      `photo.jpg` and `Album`. The list comes back in `Été`, both there; the other
      folders untouched; `unzip -l` lists `Été/Album/…` and
      `Été/photo.jpg`.
- [ ] Add `note.txt` into `Été` while the root also holds a `note.txt` (add one to the
      root first): the root's `note.txt` keeps its content.
- [ ] Add `recette.txt` (another one) into `Été`: the conflict dialog says « Dans
      l’archive » / « À ajouter ». « Garder les deux » gives `recette 2.txt`;
      « Ignorer » changes nothing; « Remplacer » replaces it.
- [ ] Add a folder `Été` at the root: « Remplacer » warns that the whole folder goes,
      and the old `Été` is gone, the new one in its place.
- [ ] A large file (200 MB): « Annuler » during the progress leaves `Vacances.zip`
      byte for byte as it was (`shasum` before and after), and no staging folder
      next to it.
- [ ] A ZIP with AES content, password not given yet: adding asks for the password,
      then adds; the new entry is AES-encrypted (`7zz l -slt`: `Method = AES-256…`).
      A 7z with hidden names: it opens with the password, the added file stays hidden
      (`7zz l` without password lists nothing).
- [ ] A `.tar.gz` or a `.rar`: no « Ajouter » button, no « Ajouter » zone; ⇧⌘A does
      nothing.
- [ ] `.DS_Store` dropped with the files is left out.

## Acceptance criteria (V1)

| Criterion | Where it is verified |
|---|---|
| Password absent from processes, logs and disk | engine: never in argv (`engine_password`); core: `Password` redacted in `Debug` (`secret::tests`); app: step 6 checks above |
| No hostile archive writes outside the destination | engine: `engine_hostile`; core: `hostile_archives_write_nothing_anywhere`, `a_selected_link_may_not_point_above_the_selection`; app: step 5 checks above |
| No partial file after cancellation | core: `cancelling_while_7zz_writes_leaves_nothing`, `stopping_at_a_conflict_leaves_no_partial_state`; app: step 5 checks above |
| A selection writes only the chosen files | core: `a_selection_writes_only_the_chosen_entries_relative_to_the_folder_shown`, `implicit_folders_can_be_selected` |
| 100k files displayed in under 2 s | core share < 500 ms (`core_perf`, release); app: step 4 checks above |
| No name visible before the password when hidden | core: `hidden_names_lock_then_unlock_with_retry`; app: step 6 checks above |
| Retry possible without reopening | core: same test; UI: `archiveMachine.test.ts` (locked → unlocking → locked → open), `jobMachine.test.ts` (password dialog); app: step 6 checks above |
| A wrong password is refused for every cipher | core: `content_passwords_are_checked_before_use` (ZipCrypto, ZIP AES, 7z), `encrypted_content_asks_for_the_password_before_writing` |
| Accented names intact after create + extract | engine: `accented_names_round_trip_byte_for_byte`; core: `every_format_round_trips_names_bytes_and_links` (NFC and NFD, all six formats); app: step 7 checks above, including 7-Zip on Windows |
| Creation never overwrites, never leaves a partial archive | core: `never_lands_over_an_existing_file`, `cancelling_leaves_nothing`, `unreadable_sources_are_named_and_nothing_is_written`, `an_archive_saved_inside_its_source_does_not_contain_itself` |
| Encrypted creation: AES-256, names hidden in 7z | core: `passwords_protect_content_and_names`; UI: `createForm.test.ts` (double entry, ASCII for ZIP, none for TAR) |
| Temp folder empty after close and after a crash | core: `temp::tests`, `staging::tests`; app: step 3 and step 5 checks above |
| Previews never write to disk | core: `inspector_details_and_previews` (bytes read from 7zz's stdout, text cut at 256 KiB, image refused over 32 MiB, thumbnails over 8 MiB); app: step 6 bis and step 11 checks above |
| Animations respect « Réduire les animations » | CSS `prefers-reduced-motion` rules for every animation; app: step 8 checks above |
| Fully usable from the keyboard | UI: native dialogs (`useModal` gives the focus back), radios and buttons; app: step 3 to step 8 checks above |
| Installs on a fresh account without a Gatekeeper alert | CI: `release.yml` fails unless `codesign`, `stapler` and `spctl` accept the app, `7zz` and the disk image (hardened runtime, timestamp, one team); app: step 9 checks above |
| Updates install only when signed with Furozip's key | plugin: minisign check before anything is replaced; CI: `release.yml` checks the updater archive's key id against `plugins.updater.pubkey` and that the app inside it is signed, notarized and stapled; app: step 12 checks above |
| ZIPs without macOS litter for Windows, none of it shown or extracted | core: `every_format_round_trips_names_bytes_and_links` (`.DS_Store`, `._name`, `__MACOSX` left out), `finder_files_stay_when_asked`, `mac_files_are_hidden_unless_asked`, `macos_files_stay_behind_unless_shown`; app: step 7 and step 15 checks above |
| Everything else | added as the steps land |
