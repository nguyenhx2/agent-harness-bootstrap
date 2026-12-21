#!/usr/bin/env python3
"""Execute one entry of route_sources.py's plan: read a source, write plain text.

Distilled from the docs-to-knowledge skill's scripts/ingest.py. Kept: the guarded optional
imports, the engine fallbacks, and the boundary markers that let a spec cite where a
statement came from. Dropped: that skill's bundle format (text.json, per-page assets, the
audit layer) - spec-builder needs readable text it can quote, not a knowledge bundle.

Output is one UTF-8 file at --out, with the boundaries the reader actually knows:

    === page 3 ===      pdf, via pymupdf
    === slide 7 ===     pptx, via python-pptx
    === sheet: Costs === xlsx, via openpyxl
    (docx has no page concept before rendering, so it carries none - saying "page 4" for a
     .docx would be a fabricated citation, which is the failure this whole skill guards.)

Every optional import is guarded and every failure names the fix. A source this cannot read
exits 2 with the reason: per reference/elicitation.md that becomes an OI-nn in section 11,
never a silent gap. That includes a reader that returns NOTHING: an empty extraction is not an
empty document, so it exits 2 and leaves an existing --out file exactly as it was. Emptiness is
judged on the document's own text, not on the sheet, table and slide headings a reader adds:
a blank workbook still has a sheet title. Plain text is
decoded strictly (UTF-8 unless --encoding says otherwise): a CP932 or CP1252 file read as UTF-8
with replacement characters would put invented text into a spec's evidence.

Usage:
    python ingest.py <source> --via native|anydoc|markitdown|read --out text.txt
    python ingest.py notes.txt --via read --encoding cp932 --out text.txt
    python ingest.py <scan.pdf> --via vision --render pages/
"""

from __future__ import annotations

import argparse
import codecs
import os
import re
import shutil
import subprocess
import sys
import tempfile
from typing import NamedTuple

TEXT_LAYER_MIN_CHARS_PER_PAGE = 80
IMAGE_EXT = (".png", ".jpg", ".jpeg", ".bmp", ".gif", ".webp", ".tif", ".tiff")
PLAIN_EXT = (".md", ".markdown", ".txt", ".log")


class Unreadable(RuntimeError):
    """The source cannot be read with what is installed. Always carries the fix."""


def need(mod: str, pip: str, lost: str):
    """Import an optional reader or explain, in one line, what its absence costs."""
    try:
        return __import__(mod)
    except ImportError:
        raise Unreadable(f"{mod} is not installed. `pip install {pip}` {lost}")


# ------------------------------------------------------------------ engines
def via_anydoc(src: str) -> str:
    anydoc = need("anydoc", "firecrawl-anydoc",
                  "reads legacy Office, OpenDocument, RTF and spreadsheets as Markdown "
                  "tables offline; without it those route to markitdown or become an OI")
    try:
        return anydoc.to_markdown(src)
    except Exception as e:
        raise Unreadable(f"anydoc could not convert {os.path.basename(src)}: "
                         f"{type(e).__name__}: {e}. Try markitdown, or ask for a re-export.")


def via_markitdown(src: str) -> str:
    exe = shutil.which("markitdown")
    if exe:
        r = subprocess.run([exe, src], capture_output=True, text=True, encoding="utf-8")
        if r.returncode == 0 and (r.stdout or "").strip():
            return r.stdout
        err = (r.stderr or "").strip()
    else:
        err = "markitdown CLI not on PATH"
    try:
        from markitdown import MarkItDown
        return MarkItDown().convert(src).text_content
    except Exception as e:
        raise Unreadable(
            f"markitdown could not convert {os.path.basename(src)} ({err}; python API: "
            f"{e}). `pip install 'markitdown[all]'` converts HTML, CSV, JSON, XML, MSG, "
            f"EPUB, notebooks, archives and URLs; or invoke the `markitdown` skill.")


# ------------------------------------------------------------------ native readers
class Extraction(NamedTuple):
    """What a reader produced, and how much of it came from the document.

    `content` counts only the characters the document itself supplied. The native readers add
    their own structure - "=== sheet: Sheet1 ===", "=== table 1 ===", "=== slide 3 ===" - and
    that text alone is not evidence of anything: a blank workbook still has a sheet title, and a
    deck of picture-only slides still has slide numbers. Judging emptiness on the joined text
    let those through as a "successful" extraction that replaced earlier evidence.
    """
    text: str
    content: int


def plain(text: str) -> Extraction:
    """A reader that adds no structure of its own: every character is the document's."""
    return Extraction(text, len(text.strip()))


def read_pdf(src: str) -> Extraction:
    fitz = need("fitz", "pymupdf",
                "reads PDF natively and keeps page boundaries; without it this PDF routes "
                "to markitdown (no page numbers) or to vision")
    doc = fitz.open(src)
    parts, chars = [], 0
    for i, page in enumerate(doc, 1):
        text = page.get_text().strip()
        chars += len(text)
        parts.append(f"=== page {i} ===\n{text}")
    n = max(doc.page_count, 1)
    doc.close()
    if chars / n < TEXT_LAYER_MIN_CHARS_PER_PAGE:
        raise Unreadable(
            f"{os.path.basename(src)} yielded {chars} characters over {n} page(s) "
            f"({chars / n:.1f}/page, under {TEXT_LAYER_MIN_CHARS_PER_PAGE}): this is a "
            f"scan, and the text layer is a lie. Re-run with `--via vision --render <dir>` "
            f"and read the pages, or ask the user for a text-bearing export. Do NOT write "
            f"requirements from what little came out.")
    return Extraction("\n\n".join(parts), chars)


def read_docx(src: str) -> Extraction:
    need("docx", "python-docx",
         "reads .docx paragraphs and tables; without it this file routes to anydoc or "
         "markitdown, which flatten table structure")
    import docx
    d = docx.Document(src)
    parts = [p.text for p in d.paragraphs if p.text.strip()]
    content = sum(len(p.strip()) for p in parts)
    for t, table in enumerate(d.tables, 1):
        parts.append(f"=== table {t} ===")
        for row in table.rows:
            vals = [c.text.strip() for c in row.cells]
            if any(vals):
                parts.append("\t".join(vals))
                content += sum(len(v) for v in vals)
    return Extraction("\n".join(parts), content)


def read_xlsx(src: str) -> Extraction:
    need("openpyxl", "openpyxl",
         "reads .xlsx sheets; without it this workbook routes to anydoc or markitdown, "
         "which give Markdown tables instead of cell rows")
    import openpyxl
    wb = openpyxl.load_workbook(src, data_only=True)
    parts, content = [], 0
    for ws in wb.worksheets:
        parts.append(f"=== sheet: {ws.title} ===")
        for row in ws.iter_rows(values_only=True):
            vals = ["" if v is None else str(v) for v in row]
            if any(v.strip() for v in vals):
                parts.append("\t".join(vals).rstrip("\t"))
                content += sum(len(v.strip()) for v in vals)
    wb.close()
    return Extraction("\n".join(parts), content)


def read_pptx(src: str) -> Extraction:
    need("pptx", "python-pptx",
         "reads .pptx slides, shapes and table cells; without it this deck routes to "
         "anydoc or markitdown, which lose slide boundaries")
    from pptx import Presentation

    def walk(shapes, out):
        for sh in shapes:
            if sh.shape_type == 6:  # group
                walk(sh.shapes, out)
            elif getattr(sh, "has_table", False):
                for row in sh.table.rows:
                    vals = [c.text_frame.text.strip() for c in row.cells]
                    if any(vals):
                        out.append("\t".join(vals))
            elif getattr(sh, "has_text_frame", False) and sh.text_frame.text.strip():
                out.append(sh.text_frame.text.strip())

    parts, content = [], 0
    for i, slide in enumerate(Presentation(src).slides, 1):
        lines: list[str] = []
        walk(slide.shapes, lines)
        content += sum(len(line.strip()) for line in lines)
        parts.append(f"=== slide {i} ===\n" + "\n".join(lines))
    return Extraction("\n\n".join(parts), content)


def read_plain(src: str, encoding: str = "utf-8") -> str:
    try:
        with open(src, encoding=encoding) as f:
            return f.read()
    except UnicodeDecodeError as e:
        raise Unreadable(
            f"{os.path.basename(src)} is not valid {encoding} ({e.reason} at byte {e.start}). "
            f"If it is another encoding, say which: `--encoding cp932` (Japanese Windows), "
            f"`--encoding cp1252` (Western Windows). Text decoded with substitutions would put "
            f"characters the source never had into the spec.")


NATIVE = {".pdf": read_pdf, ".docx": read_docx, ".xlsx": read_xlsx, ".xlsm": read_xlsx,
          ".pptx": read_pptx}


# ------------------------------------------------------------------ vision
def render_pages(src: str, out_dir: str) -> list[str]:
    """Rasterize, ONLY for the vision route. A readable document is never rendered here:
    docs-to-knowledge renders everything because it cross-checks diagrams against text;
    a BA quoting a readable PDF gains nothing from a PNG of it."""
    os.makedirs(out_dir, exist_ok=True)
    if src.lower().endswith(IMAGE_EXT):
        dest = os.path.join(out_dir, os.path.basename(src))
        shutil.copy(src, dest)
        return [dest]
    fitz = need("fitz", "pymupdf",
                "rasterizes PDF pages for a vision read; without it a scanned PDF cannot "
                "be read at all and must become an OI-nn")
    doc = fitz.open(src)
    made = []
    for i, page in enumerate(doc, 1):
        dest = os.path.join(out_dir, f"p{i:03d}.png")
        page.get_pixmap(matrix=fitz.Matrix(2, 2)).save(dest)
        made.append(dest)
    doc.close()
    return made


# ------------------------------------------------------------------ driver
def extract(src: str, via: str, encoding: str = "utf-8") -> Extraction:
    if re.match(r"^https?://", src, re.I):
        return plain(via_markitdown(src))
    if not os.path.isfile(src):
        raise Unreadable(f"{src} does not exist or is not a file.")
    ext = os.path.splitext(src)[1].lower()
    if via == "read" or (via == "auto" and ext in PLAIN_EXT):
        return plain(read_plain(src, encoding))
    if via == "anydoc":
        return plain(via_anydoc(src))
    if via == "markitdown":
        return plain(via_markitdown(src))
    reader = NATIVE.get(ext)
    if reader is None:
        raise Unreadable(
            f"no native reader for `{ext or 'a file with no extension'}` in this skill. "
            f"route_sources.py routes it to anydoc or markitdown; if neither is installed, "
            f"ask the user to re-export as PDF, DOCX, XLSX, PPTX or Markdown.")
    return reader(src)


def main() -> int:
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8", errors="replace")
        sys.stderr.reconfigure(encoding="utf-8", errors="replace")
    ap = argparse.ArgumentParser(description="Read one source into plain text.")
    ap.add_argument("source", help="file path or http(s) URL")
    ap.add_argument("--via", default="auto",
                    choices=("auto", "native", "read", "anydoc", "markitdown", "vision"),
                    help="who owns the text layer (route_sources.py decides this)")
    ap.add_argument("--out", help="write the extracted text here")
    ap.add_argument("--render", help="vision route only: write page images here")
    ap.add_argument("--encoding", default="utf-8",
                    help="plain-text sources only: their encoding (default utf-8, decoded "
                         "strictly)")
    a = ap.parse_args()
    try:
        codecs.lookup(a.encoding)
    except LookupError:
        sys.stderr.write(f"--encoding {a.encoding}: not an encoding Python knows.\n")
        return 2

    try:
        if a.via == "vision":
            if not a.render:
                sys.stderr.write("--via vision needs --render <dir>: there is no text to "
                                 "write, only pages for a vision agent to read.\n")
                return 2
            made = render_pages(a.source, a.render)
            print(f"{os.path.basename(a.source)}: no trustworthy text layer. "
                  f"{len(made)} page image(s) -> {a.render}")
            print("  Read them with a vision agent and say in the spec that the content "
                  "was read from pixels.")
            return 0
        text, content = extract(a.source, a.via, a.encoding)
        if content == 0 or not text.strip():
            raise Unreadable(
                f"the {a.via} reader returned no text from the document itself (only "
                f"the reader's own sheet, table or slide headings, if anything). An empty "
                f"extraction is not an empty "
                f"document: the file is blank, image-only, or the reader failed quietly. Try "
                f"another route (route_sources.py --prefer-markitdown, or --via vision for a "
                f"scan), or ask the user for a text-bearing export.")
    except Unreadable as e:
        sys.stderr.write(f"UNREADABLE {os.path.basename(a.source) or a.source}: {e}\n")
        sys.stderr.write("  This is an OI-nn in section 11 naming the file, why it cannot "
                         "be read, and the fix above. Never a silent gap.\n")
        return 2

    if not a.out:
        sys.stdout.write(text)
        return 0
    write_atomically(a.out, text)
    print(f"{os.path.basename(a.source) or a.source}: {content} chars via {a.via} "
          f"-> {a.out}")
    return 0


def write_atomically(path: str, text: str) -> None:
    """Write next to the destination, then rename: a failed write never truncates the old file."""
    parent = os.path.dirname(os.path.abspath(path))
    os.makedirs(parent, exist_ok=True)
    fd, tmp = tempfile.mkstemp(prefix=".ingest-", dir=parent)
    try:
        with os.fdopen(fd, "w", encoding="utf-8", newline="\n") as f:
            f.write(text)
        os.replace(tmp, path)
    except BaseException:
        try:
            os.unlink(tmp)
        except OSError:
            pass
        raise


def cli() -> int:
    """main() with one-line errors: an agent reads stderr, and a traceback is noise to it."""
    try:
        return main()
    except KeyboardInterrupt:
        return 130
    except (OSError, ValueError) as e:
        sys.stderr.write(f"error: {type(e).__name__}: {' '.join(str(e).split())}\n")
        return 2
    except Exception as e:  # noqa: BLE001 - one line; the traceback is opt-in
        if os.environ.get("SPEC_BUILDER_DEBUG"):
            raise
        sys.stderr.write(f"error: unexpected {type(e).__name__}: {' '.join(str(e).split())} "
                         f"(set SPEC_BUILDER_DEBUG=1 for the traceback)\n")
        return 2


if __name__ == "__main__":
    sys.exit(cli())
