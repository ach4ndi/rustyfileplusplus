# Extra Features Guide (`folder-personal` branch)

This guide covers the additional tools, search modes, viewers, and portable utilities added on the `folder-personal` branch of **rustyfiles**.

All features are designed to be **portable-first**:
- Configuration files live under `<exe_dir>\config\`.
- Optional external CLI helpers live under `<exe_dir>\tools\` (never required to run the app).
- Windows Explorer / registry shell integration is **off by default**.

---

## 1. Search Modes & Command Palette

### Advanced Search — Three Modes
Open **Advanced Search** from the search bar or toolbar and pick one of the three modes at the top:

#### A. `Standard` Mode (Default)
Organized into tabs modeled after classic power-user finders:
- **Name & Location:** Standard, Wildcard, or Regex matching, multi-select file type presets, subfolder/hidden/depth toggles.
- **Size:** Min/max size with unit selector (`Bytes`, `KB`, `MB`, `GB`, `TB`).
- **Date:** Modified, Created, or Accessed (`Between`, `Before`, `After`, or relative window).
- **Attributes:** `Match Any` / `Match All` / `Match Only` with standard + NTFS attributes (`C`, `E`, `T`, `I`, `P`, `F`, `O`).
- **Length & Depth:** Filter by filename length, folder path length, full path length, or depth from root.
- **Owner & Group:** Filter by `DOMAIN\Owner` or `DOMAIN\Group`.
- **Tags:** Match comma-separated rustyfiles tags.
- **Contents (Multiline):** Multiline textarea supporting:
  - `Exact block` — match literal multi-line text
  - `Any line (OR)` — match if any non-empty line matches
  - `All lines (AND)` — match if every non-empty line matches
  - Modes: `Normal`, `Whole word`, `Wildcard`, `Regex`, plus `Match case`, `Invert`, `Hex string`, and `Metadata`.
- **Excluded:** Semicolon-separated folder names/globs to skip (e.g. `.git;node_modules;target;*.tmp`).

#### Everything-Style Inline Filter Syntax
Inside the `Standard` Name box, typing any filter token activates inline Everything-style parsing automatically:

| Example | Meaning |
| --- | --- |
| `ext:pdf;docx invoice` | PDF or DOCX files containing `invoice` |
| `size:>100mb` | Files larger than 100 MB |
| `size:10mb..50mb` | Files between 10 MB and 50 MB |
| `dm:today`, `dm:last7d`, `dm:thismonth` | Modified within the timeframe |
| `folder:src` / `file:report` | Match folders only / files only |
| `path:projects` | Match against the full path |
| `jpg\|png` | OR alternatives |
| `report !draft` | Exclude items containing `draft` |

#### B. `Query (SQL)` Mode
Write `fselect`-style queries directly:
```sql
SELECT path, size WHERE size > 50mb AND ext IN ('mp4', 'mkv') ORDER BY size DESC LIMIT 25
```
- Built-in evaluator supports `SELECT`, `FROM`, `WHERE`, `AND`, `OR`, `NOT`, parentheses, `=`, `!=`/`<>`, `<`, `<=`, `>`, `>=`, `LIKE`/`ILIKE` (`%`/`*`), `IN (...)`/`NOT IN (...)`, size units (`b`, `kb`, `mb`, `gb`, `tb`), `ORDER BY [ASC|DESC]`, and `LIMIT N`.
- If `fselect.exe` is installed in `<exe_dir>\tools\`, unsupported advanced queries (e.g., `GROUP BY`, `HAVING`, EXIF, hashes) automatically fall back to `fselect.exe`.

#### C. `Document` Mode
Offline full-text search inside documents, with ranked results and inline context snippets:
- **Built-in formats (zero extra tools):**
  - **Office:** `DOCX`, `XLSX`, `PPTX`, `DOCM`, `XLSM`, `PPTM`
  - **OpenDocument:** `ODT`, `ODS`, `ODP`
  - **eBooks:** `EPUB`
  - **Text/Markup/Code:** `HTML`, `HTM`, `MD`, `TXT`, `CSV`, `TSV`, `RTF`, `LOG`, source code & config files
  - **PDF:** lightweight built-in text fallback for simple PDFs
- **Optional upgrades (`<exe_dir>\tools\`):**
  - `pdftotext.exe` for layout-accurate PDF text extraction
  - `tesseract.exe` for screenshot & scanned image OCR (opt-in under **Settings › Extra Feature › Document Search & OCR**)
- Supports `"exact phrase"`, `!exclude`, and multiple AND terms.

### Command Palette Channels (`Ctrl+Shift+P` / `F1`)
- Click **`Commands | Folders | Tabs`** pills or press **`Ctrl+T`** to switch channels without closing the palette.
- Extended fuzzy match syntax (inspired by `television`):
  - `'term` exact substring · `^term` prefix · `term$` suffix · `!term` negate · space-separated AND tokens.

---

## 2. Built-in Media & Document Viewers

All internal viewers open in new tabs on double-click (configurable under **Settings › Extra Feature**):

- **Image Viewer:** Supports static and animated formats (`PNG`/`APNG`, `JPEG`, `GIF`, `WebP`, `AVIF`, `JPEG XL`, etc.) with `Left`/`Right`/`A`/`D` navigation, `Space` play/pause, `0`/`F` fit, `1` 1:1, `+`/`-` zoom, wheel zoom, double-click Fit/1:1, and drag-to-pan.
- **Comic Viewer (`CBZ`/`CBR`/`CB7`):** Left thumbnail sidebar, LTR/RTL reading direction, `Left`/`Right`/`A`/`D`, `Space`/`PageDown`, `1`–`4`/`0` zoom presets, `Ctrl+Wheel` zoom, and side click zones.
- **EPUB Viewer:** Chapter navigation, bookmarks, `Left`/`Right`/`[`/`]`, `Up`/`Down`, `Space`/`PageDown`, `+`/`-` font size, `B` bookmark, `T` toggle TOC.
- **Font Viewer (`OTF`/`TTF`/`WOFF`/`WOFF2`):** Specimen preview with editable template text, character/glyph table, font metadata, and variable font axis controls (when supported by the font).

---

## 3. Disk, File & Analysis Tools

- **Disk Usage & Treemap:** Drive/folder breakdown with treemap and multi-format report export (`CSV`, `XLSX`, `HTML`, `PDF`).
- **Duplicate Finder:** Standard file hash plus perceptual image hashing (`aHash`, `dHash`, `pHash`, `wHash`, `PDQ`, `ColorHash`, `Blockhash`, `TMK`, `Radon/Polar`). Dedicated `Results` and `File List` tabs.
- **Empty Folder Removal:** Tree/list views, multi-select, and permanent delete.
- **Folder Compare:** Side-by-side left/right folder comparison with context-menu "Add to Folder Compare".
- **Batch Hashing:** 26 algorithms (MD5, SHA-1/2/3, SHAKE, BLAKE2/3, xxHash, CRC, Adler) with `Results`, `Algorithms & Options`, and `File List` tabs (supports Paste from Clipboard & Import `.txt`).
- **Batch Timestamps & Attributes:** Set/shift/filename-to-time + tri-state attributes.
- **Permissions Reporter:** 6-tab NTFS ACL & share viewer (`Folder Tree`, `Folder Permissions`, `File Permissions`, `File Owners`, `Share Permissions`, `Dir List`).
- **Folder Monitor:** Real-time filesystem event watcher with CSV export.
- **File Organizer:** 4-step workflow (`Scan → Analyze → Review → Apply Changes`) by extension, binary magic, filename, content-aware, or optional local/API AI.
- **Bulk Create:** Create multiple folders and text files from input lines or clipboard.
- **Split & Combine:** Split large files into parts with configurable prefix and recombine them.

---

## 4. Forensics, NTFS & System Tools

- **NTFS Tools (Tier 1):** Alternate Data Streams (ADS) / `Zone.Identifier` inspector & Unblock, USN Change Journal viewer, and Volume Info.
- **Time Machine:** Browse Windows VSS shadow copies alongside USN timeline events and restore deleted/modified files (when accessible).
- **Hex Viewer:** Chunked offset + hex + ASCII viewer with jump-to-offset, hex/ASCII search, and magic-byte detection.
- **MACB Metadata Timeline:** Chronological `Created`/`Modified`/`Accessed` (+ optional USN) timeline with CSV export.
- **Quick Triage:** Extract ASCII/UTF-16 strings, URLs, emails, IPv4 addresses, detect extension vs magic-byte mismatches, and run optional `yara.exe` rules.
- **File Locker / Unlocker:** Inspect processes locking a file/folder via Windows Restart Manager API and optionally terminate the locking process or schedule delete on reboot.

---

## 5. Settings › Extra Feature & Portable `tools\` Reference

Open **Settings › Extra Feature › Additional Tools** to inspect which optional binaries are available in `<exe_dir>\tools\` or `PATH`:

| Tool | Purpose |
| --- | --- |
| `smartctl.exe` | Detailed SMART attributes, error log & temperature log (Drive Health) |
| `git.exe` | File history & repository log tabs |
| `7z.exe` | Extended archive extraction/creation helper |
| `ffmpeg.exe` | Optional media conversion helper |
| `rg.exe` | Fast full-text content search with line snippets |
| `fd.exe` | Fast streaming filename fallback on non-indexed drives |
| `yara.exe` | Custom rule scanning in Quick Triage |
| `uffs.exe` | Optional direct NTFS MFT CLI search helper (elevated) |
| `tv.exe` | Optional terminal fuzzy finder with custom TOML channels |
| `fselect.exe` | Optional full SQL-like query delegation (`GROUP BY`, EXIF, hashes) |
| `pdftotext.exe` | Layout-accurate PDF text extraction in Document Search |
| `tesseract.exe` | Opt-in screenshot & scanned image OCR in Document Search |

---

## 6. Quick Tips
- Keep rustyfiles portable by placing all config overrides inside `<exe_dir>\config\` and optional CLI tools inside `<exe_dir>\tools\`.
- Run **Settings › Extra Feature › Document Search & OCR** to toggle OCR, skip cloud placeholders (OneDrive/Dropbox), or restrict indexed file formats.
- For large drives, prefer `Standard` mode with Everything-style tokens (`ext:pdf size:>10mb`) or `Document` mode scoped to a project/Documents folder for the fastest results.
