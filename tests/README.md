# Files for the manual checks

The steps of [`TESTING.md`](../TESTING.md) work on files and archives made by
`prepare.sh`, one folder per step, in `~/Desktop/furozip-tests`:

```bash
tests/prepare.sh 17
```

Several steps can be given (`tests/prepare.sh 16 17`), or none for all of them: a
few minutes and about 600 MB. `--out <folder>` puts them somewhere else. A step's folder is
made anew each time, so run it again to start over; the script refuses an output
folder it did not make.

It needs a 7-Zip: the repository's (`scripts/fetch-7zz.sh`) or the one inside
Furozip.app in Applications. Every protected archive opens with `zq-furozip-6`.

| Folder | Holds |
|---|---|
| `fz4` | `100k-nested.zip`, `100k-flat.7z` (these two need Rust), one archive per format, an old Windows ZIP, `note.txt` which is no archive |
| `fz5` | `Projet.zip`, two hostile archives, `Big.7z` (long to extract) |
| `fz6` | one archive per kind of encryption, `Slow.7z` |
| `fz6b` | `Panels.zip` and `Locked.7z`: pictures, text, folders |
| `fz7` | the folder `Vacances` to compress, with Finder litter and a link |
| `fz8` | `Types.zip`, one file of each kind |
| `fz11` | `Vues.zip` and `Vues.7z`: pictures for the thumbnails |
| `fz13` | archives to right-click in the Finder, files to compress |
| `fz15` | a ZIP with its `__MACOSX` folder (Mac only) |
| `fz16` | archives to drag from, the empty folder `Arrivée` to drop on |
| `fz17` | archives to add to, and in `Ajouts` the files to add |
| `fz18` | the same small project as ZIP, 7z, TAR, TAR.GZ and encrypted 7z, to change |

`files/` holds what the script cannot make: drawings standing in for photos, a RAR
archive (7-Zip only reads that format) and a ZIP with names in code page 850, as
Windows wrote them. All were generated for Furozip and are under its license.

The automated tests are elsewhere: `crates/*/tests` and next to the code.
