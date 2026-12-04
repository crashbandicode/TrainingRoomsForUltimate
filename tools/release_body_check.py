"""Offline limits for the canonical TrainingRooms release body.

Run from the repository with python3 -I tools/release_body_check.py BODY [--replaced].
Use --counts-only to report visible and total words in an older body without validating it.
Exit 0 means clean; exit 1 means the body or a required file failed a check.

Rules (each diagnostic reports its rule name and the body line):
  lead        The first two lines are the exact Forgejo video and GitHub picture markup,
              with one shared clip name and no other video embeds.
  clip        The Pages MP4 exists as a regular blob in HEAD under docs/media/. Its blob
              ID is the video src ID and its working-tree copy, when present, matches.
  preview     The matching WebP is animated, loops, is 480 px wide, lasts 4–6 seconds
              at an average of at least 10 frames/sec, and is at most 1,000,000 bytes.
              The PNG fallback must contain one fully transparent pixel.
  shape       A one-line italic caption, a one-sentence intro, one canonical New table
              (1–6 rows), the Download/Install/requirements line, and 1–2 testing
              sentences precede one closed "Tests, file and known limits" details block.
              ATX headings may be used between the visible prose and table blocks.
  replaced    A replaced pre-release has 2–4 New rows and a visible "Replaced by [tag](URL)."
  budget      At most 200 visible words (150 when replaced), at most 900 overall. Count
              visible labels, headings and captions, excluding URLs, image alt text
              and formatting. The closed details summary still counts as visible.
  readable    At most 15 words per table cell, 60 characters per italic caption, and
              two sentences per paragraph or individual list item.
  link        Markdown and HTML link destinations must be absolute HTTP(S) URLs.

The encoding check reads container metadata and verifies the PNG pixel. Which moment
the animation shows, which rows have available clips, and the test claims require review.
"""

import argparse
from html import unescape
from html.parser import HTMLParser
from pathlib import Path
import re
import struct
import subprocess
from urllib.parse import urlsplit
import zlib

import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from docs_check import CODE_SPAN, mask_blocks, mask_inline_code, parse_destination, parse_links


FORGE_MEDIA = "https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/"
PAGES = "https://crashbandicode.github.io/TrainingRoomsForUltimate/"
PAGES_MEDIA = PAGES + "docs/media/"
VIDEO = re.compile(rf'<video src="{re.escape(FORGE_MEDIA)}([0-9a-f]{{40}})" autoplay controls></video>')
PICTURE = re.compile(
    rf'<a href="{re.escape(PAGES_MEDIA)}([A-Za-z0-9_-][A-Za-z0-9_.-]*)\.mp4">'
    rf'<picture><source media="\(min-width: 1px\)" srcset="{re.escape(PAGES_MEDIA)}previews/\1\.webp">'
    rf'<img src="{re.escape(PAGES_MEDIA)}previews/blank\.png" alt="Watch: [^"<>\r\n]+"></picture></a>'
)
DETAILS = '<details><summary>Tests, file and known limits</summary>'
DETAILS_TAG = re.compile(r"</?(?:details|summary)(?=[\s/>])", re.I)
OTHER_VIDEO = re.compile(r"</?video(?=[\s/>])", re.I)
TABLE_HEADER = "| New | What you can do |"
TABLE_DIVIDER = "| --- | --- |"
DIVIDER_CELL = re.compile(r":?-{3,}:?")
CAPTION = re.compile(r"\*(?![\s*])(.+?)(?<!\s)\*")
HEADING = re.compile(r"#{1,6}\s")
LIST_START = re.compile(r"^(?:[-*+]|\d+[.)])\s+")
LINK_LABEL = re.compile(r"(!?)\[([^\[\]\n]*)\](\(|\[[^\]\n]*\])")
TAG = re.compile(r"<[/!]?[A-Za-z][^>]*>")
REF_DEFINITION = re.compile(r"^ {0,3}\[[^\]\n]+\]:")
ABBREVIATION = re.compile(r"\b(?:(?:[A-Za-z]\.){2,}|(?:Mr|Mrs|Ms|Dr|Jr|Sr|vs)\.)")
SENTENCE_END = re.compile(r"""[.!?]+(?:["'”’)\]]*)(?=\s|$)""")


def shown(text):
    """Render inline text for the release-body counts and limits."""
    parts, cursor = [], 0
    for match in LINK_LABEL.finditer(text):
        if match.start() < cursor:
            continue
        end = match.end()
        if match[3] == "(":
            parsed = parse_destination(text, end)
            if parsed is None:
                continue
            _, end = parsed
        parts.append(text[cursor:match.start()])
        if not match[1]:
            parts.append(match[2])
        cursor = end
    parts.append(text[cursor:])
    text = "".join(parts)
    text = re.sub(r"<?https?://[^\s<>]+>?", "", text)
    text = TAG.sub("", text)
    text = CODE_SPAN.sub(r"\2", text)
    text = re.sub(r"([*_~]{1,3})(?=\w)(.+?)(?<=\w)\1", r"\2", text)
    return unescape(text).strip()


def words(text):
    return sum(bool(re.search(r"\w", token)) for token in shown(text).split())


def sentence_count(text):
    visible = ABBREVIATION.sub(lambda match: match[0].replace(".", "\0"), shown(text))
    ends = list(SENTENCE_END.finditer(visible))
    return len(ends) + bool(visible and (not ends or visible[ends[-1].end():].strip()))


def table_cells(line):
    line = line.strip()
    parts = re.split(r"(?<!\\)\|", line.strip("|"))
    return [part.strip().replace(r"\|", "|") for part in parts]


def table_rows(lines):
    """Markdown table spans, including details tables with omitted outer pipes."""
    tables = {}
    index = 0
    while index + 1 < len(lines):
        header = table_cells(lines[index])
        divider = table_cells(lines[index + 1])
        if ("|" not in lines[index] and "|" not in lines[index + 1]) or (
            len(header) != len(divider) or not all(map(DIVIDER_CELL.fullmatch, divider))
        ):
            index += 1
            continue
        end = index + 2
        while end < len(lines) and lines[end].strip() and "|" in lines[end]:
            end += 1
        tables[index] = end
        index = end
    return tables


def word_counts(text):
    """Return (visible, total), including summaries and prose on legacy pages."""
    total = visible = depth = 0
    for line in re.sub(r"<!--.*?-->", "", text, flags=re.S).splitlines():
        if REF_DEFINITION.match(line):
            continue
        opens = len(re.findall(r"<details(?=[\s/>])", line, re.I))
        closes = len(re.findall(r"</details\s*>", line, re.I))
        count = sum(words(cell) for cell in table_cells(line)) if "|" in line else words(line)
        total += count
        if not depth:
            visible += count
        depth = max(0, depth + opens - closes)
    return visible, total


def git(root, *args):
    return subprocess.run(
        ["git", "-C", str(root), *args], capture_output=True, text=True,
        timeout=15, check=True,
    ).stdout.strip()


def check_clip(root, stem, blob):
    rel = f"docs/media/{stem}.mp4"
    entry = git(root, "ls-tree", "HEAD", "--", rel)
    match = re.fullmatch(rf"100(?:644|755) blob ([0-9a-f]{{40}})\t{re.escape(rel)}", entry)
    if not match:
        raise ValueError(f"{rel} is not a committed MP4 file in HEAD")
    if match[1] != blob:
        raise ValueError(f"the lead MP4 {rel} has blob {match[1]}, not {blob}")
    path = root / rel
    if path.is_symlink() or (path.exists() and (
        not path.is_file() or git(root, "hash-object", "--no-filters", "--", rel) != blob
    )):
        raise ValueError(f"the working-tree clip {rel} differs from the committed clip")


def riff_chunks(data):
    offset = 0
    while offset + 8 <= len(data):
        kind, size = struct.unpack_from("<4sI", data, offset)
        start = offset + 8
        offset = start + size + size % 2
        if offset > len(data):
            raise ValueError("truncated WebP chunk")
        yield kind, data[start:start + size]
    if offset != len(data):
        raise ValueError("truncated WebP chunk header")


def uint24(data):
    return int.from_bytes(data, "little")


def check_webp(path):
    with path.open("rb") as stream:
        data = stream.read(1_000_001)
    if len(data) > 1_000_000:
        raise ValueError("preview exceeds 1 MB (1,000,000 bytes)")
    if len(data) < 12 or data[:4] != b"RIFF" or data[8:12] != b"WEBP" or (
        int.from_bytes(data[4:8], "little") != len(data) - 8
    ):
        raise ValueError("preview must be a complete WebP RIFF file")
    chunks = list(riff_chunks(data[12:]))
    if not chunks or chunks[0][0] != b"VP8X" or len(chunks[0][1]) != 10 or not chunks[0][1][0] & 2:
        raise ValueError("preview must be an animated WebP")
    canvas = chunks[0][1]
    width, height = uint24(canvas[4:7]) + 1, uint24(canvas[7:10]) + 1
    if width != 480:
        raise ValueError(f"preview width is {width} px (expected 480)")
    animation = [chunk for kind, chunk in chunks if kind == b"ANIM"]
    if len(animation) != 1 or len(animation[0]) != 6 or animation[0][4:] != b"\0\0":
        raise ValueError("preview must loop indefinitely")
    durations = []
    for kind, chunk in chunks:
        if kind != b"ANMF":
            continue
        if len(chunk) < 16:
            raise ValueError("preview has a truncated frame")
        x, y = 2 * uint24(chunk[:3]), 2 * uint24(chunk[3:6])
        frame_width, frame_height = uint24(chunk[6:9]) + 1, uint24(chunk[9:12]) + 1
        if x + frame_width > width or y + frame_height > height:
            raise ValueError("preview frame extends outside the canvas")
        frames = [payload for kind, payload in riff_chunks(chunk[16:]) if kind in (b"VP8 ", b"VP8L")]
        if len(frames) != 1 or not frames[0]:
            raise ValueError("preview frame must contain an image")
        duration = uint24(chunk[12:15])
        if not duration:
            raise ValueError("preview frame duration must be positive")
        durations.append(duration)
    milliseconds = sum(durations)
    if len(durations) < 2 or not 4000 <= milliseconds <= 6000:
        raise ValueError(f"preview must have multiple frames and last 4–6 seconds (found {milliseconds} ms)")
    if len(durations) * 1000 < milliseconds * 10:
        raise ValueError("preview must average at least 10 frames per second")


def png_chunks(data):
    offset = 8
    while offset + 12 <= len(data):
        size, kind = struct.unpack_from(">I4s", data, offset)
        start = offset + 8
        end = start + size
        if end + 4 > len(data) or zlib.crc32(data[offset + 4:end]) != struct.unpack_from(">I", data, end)[0]:
            break
        yield kind, data[start:end]
        offset = end + 4
    if offset != len(data):
        raise ValueError("invalid PNG chunk length or checksum")


def check_blank(path):
    with path.open("rb") as stream:
        data = stream.read(1_000_001)
    if len(data) > 1_000_000 or not data.startswith(b"\x89PNG\r\n\x1a\n"):
        raise ValueError("blank.png must be a PNG")
    chunks = list(png_chunks(data))
    if not chunks or chunks[0][0] != b"IHDR" or len(chunks[0][1]) != 13 or chunks[-1] != (b"IEND", b""):
        raise ValueError("blank.png must be a complete PNG")
    width, height, depth, kind, compression, filtering, interlace = struct.unpack(">IIBBBBB", chunks[0][1])
    channels = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}.get(kind)
    valid_depths = (1, 2, 4, 8) if kind == 3 else (8, 16)
    if kind == 0:
        valid_depths += (1, 2, 4)
    if (width, height) != (1, 1) or not channels or depth not in valid_depths or (
        compression or filtering or interlace not in (0, 1)
    ):
        raise ValueError("blank.png must be a 1×1 PNG")
    compressed = b"".join(payload for name, payload in chunks if name == b"IDAT")
    decoder = zlib.decompressobj()
    length = 1 + (channels * depth + 7) // 8
    row = decoder.decompress(compressed, length + 1)
    if len(row) != length or not decoder.eof or decoder.unused_data or row[0] > 4:
        raise ValueError("invalid blank.png image data")
    # With one pixel, every PNG filter has zero-valued neighbors.
    palette = next((payload for name, payload in chunks if name == b"PLTE"), b"")
    transparency = next((payload for name, payload in chunks if name == b"tRNS"), b"")
    if kind in (4, 6):
        transparent = not any(row[-(depth // 8):])
    elif kind == 3:
        index = row[1] >> (8 - depth)
        transparent = 3 * index + 3 <= len(palette) and index < len(transparency) and transparency[index] == 0
    else:
        if depth < 8:
            samples = [row[1] >> (8 - depth)]
        elif depth == 8:
            samples = row[1:]
        else:
            samples = struct.unpack(f">{channels}H", row[1:])
        transparent = transparency == b"".join(sample.to_bytes(2, "big") for sample in samples)
    if not transparent:
        raise ValueError("blank.png must be fully transparent")


class HTMLLinks(HTMLParser):
    def __init__(self):
        super().__init__()
        self.links = []

    def handle_starttag(self, tag, attrs):
        for name, value in attrs:
            if name in ("href", "src", "poster"):
                self.links.append((self.getpos()[0], value or ""))
            elif name == "srcset":
                for item in (value or "").split(","):
                    self.links.append((self.getpos()[0], next(iter(item.split()), "")))


def absolute(url):
    try:
        parsed = urlsplit(unescape(url))
    except ValueError:
        return False
    return parsed.scheme in ("http", "https") and bool(parsed.hostname) and not re.search(r"[\s\\]", url)


def prose_blocks(lines, tables):
    """Return the start line and text of every non-heading, non-table block."""
    result = []
    start, pieces = 0, []
    excluded = {index for begin, end in tables.items() for index in range(begin, end)}
    for index, raw in enumerate(lines):
        line = raw.strip()
        if (not line or index in excluded or HEADING.match(line) or LIST_START.match(line)
                or CAPTION.fullmatch(line) or REF_DEFINITION.match(line) or DETAILS_TAG.match(line)):
            if pieces:
                result.append((start, " ".join(pieces)))
                pieces = []
            if (not line or index in excluded or HEADING.match(line)
                    or CAPTION.fullmatch(line) or REF_DEFINITION.match(line) or DETAILS_TAG.match(line)):
                continue
        if not pieces:
            start = index
        pieces.append(LIST_START.sub("", line, count=1))
    if pieces:
        result.append((start, " ".join(pieces)))
    return result


def validate(text, root, replaced=False):
    problems = []

    def fail(rule, index, message):
        problems.append((rule, index + 1, message))

    lines = text.splitlines()
    video = VIDEO.fullmatch(lines[0]) if lines else None
    picture = PICTURE.fullmatch(lines[1]) if len(lines) >= 2 else None
    if not video:
        fail("lead", 0, "first line must be the empty Forgejo video with autoplay and controls")
    if not picture:
        fail("lead", 1, "second line must be the Pages clip, matching WebP and exact blank image markup")
    plain = mask_blocks(text)
    clean_lines = plain.splitlines()
    for index, line in enumerate(mask_inline_code(plain).splitlines()[1:], 1):
        if OTHER_VIDEO.search(line):
            fail("lead", index, "only the lead line may embed a video")
    if picture:
        stem = picture[1]
        if video:
            try:
                check_clip(root, stem, video[1])
            except (OSError, ValueError, subprocess.SubprocessError) as error:
                fail("clip", 1, str(error))
        previews = root / "docs/media/previews"
        for check, path in ((check_webp, previews / f"{stem}.webp"), (check_blank, previews / "blank.png")):
            try:
                check(path)
            except (OSError, ValueError, zlib.error) as error:
                fail("preview", 1, f"{path.name}: {error}")

    parsed = parse_links(text)
    html = HTMLLinks()
    html.feed(mask_inline_code(plain))
    html.close()
    # parse_links also handles reference definitions. Use a set to avoid reporting
    # an href twice when both parsers pick up the same link.
    destinations = {(link.line, link.target) for link in parsed.links} | set(html.links)
    for number, target in sorted(destinations):
        if not absolute(target):
            fail("link", number - 1, f"use an absolute HTTP(S) URL for {target!r}")
    for number, snippet in parsed.bad:
        fail("link", number - 1, f"malformed Markdown link {snippet!r}")
    for number, label in parsed.refs:
        if label and label not in parsed.defs:
            fail("link", number - 1, f"undefined Markdown reference {label!r}")

    starts = [index for index, line in enumerate(clean_lines) if line == DETAILS]
    closes = [index for index, line in enumerate(clean_lines) if line == "</details>"]
    details = starts[0] if starts else len(lines)
    details_tags = DETAILS_TAG.findall(mask_inline_code(plain))
    if (len(starts) != 1 or len(closes) != 1 or len(details_tags) != 4 or not closes
            or details >= closes[0] or not any(line.strip() for line in clean_lines[details + 1:closes[0]])
            or any(line.strip() for line in clean_lines[closes[0] + 1:])):
        fail("shape", details, "finish with one nonempty, closed Tests, file and known limits details block")
    elif not (details and not lines[details - 1].strip() and not lines[details + 1].strip()
              and not lines[closes[0] - 1].strip()):
        fail("shape", details, "put blank lines before the details block and around its Markdown contents")

    tables = table_rows(clean_lines)
    new = [index for index in tables if clean_lines[index] == TABLE_HEADER]
    first_table = new[0] if new else details
    if (len(new) != 1 or first_table >= details or clean_lines[first_table + 1] != TABLE_DIVIDER
            or sum(index < details for index in tables) != 1):
        fail("shape", first_table, "use one canonical New table outside details")
    if len(new) == 1:
        end = tables[first_table]
        minimum, maximum = (2, 4) if replaced else (1, 6)
        if not minimum <= end - first_table - 2 <= maximum:
            fail("replaced" if replaced else "shape", first_table, f"the New table needs {minimum}–{maximum} rows")
        for index in range(first_table + 2, end):
            cells = table_cells(clean_lines[index])
            if len(cells) != 2 or not all(map(words, cells)):
                fail("shape", index, "each New row needs two nonempty cells")

    for begin, end in tables.items():
        for index in (begin, *range(begin + 2, end)):
            for cell in table_cells(clean_lines[index]):
                count = words(cell)
                if count > 15:
                    fail("readable", index, f"table cell has {count} words (at most 15)")

    lead_caption = next((index for index in range(2, first_table) if clean_lines[index].strip()), None)
    if (lead_caption != 3 or len(lines) <= 4 or lines[2].strip() or lines[4].strip()
            or not CAPTION.fullmatch(lines[3])):
        fail("shape", 2, "place an italic, single-line caption between blank lines immediately after the lead")
    for index, line in enumerate(clean_lines):
        if (caption := CAPTION.fullmatch(line.strip())) and len(shown(caption[1])) > 60:
            fail("readable", index, "caption has more than 60 visible characters")

    blocks = prose_blocks(["", "", *clean_lines[2:]], tables)
    for index, block in blocks:
        if sentence_count(block) > 2:
            fail("readable", index, "paragraph or list item has more than two sentences")
    intro = [(index, block) for index, block in blocks if index < first_table]
    if len(intro) != 1 or sentence_count(intro[0][1]) != 1:
        fail("shape", intro[0][0] if intro else 4, "follow the caption with one sentence introducing the release")

    after_table = [(index, block) for index, block in blocks if first_table < index < details]
    replacement = re.compile(r"Replaced by \[v\d+\.\d+\.\d+(?:[-.][\w.-]+)?\]\((https?://[^\s)]+)\)\.")
    marked = [(index, block) for index, block in after_table if block.startswith("Replaced by ")]
    if replaced and (len(marked) != 1 or not replacement.fullmatch(marked[0][1])):
        fail("replaced", first_table, "include one visible line: Replaced by [vX.Y.Z](absolute release URL).")
    elif not replaced and marked:
        fail("replaced", marked[0][0], "pass --replaced for a release with a Replaced by line")
    rest = [(index, block) for index, block in after_table if (index, block) not in marked]
    download_install = re.compile(
        r"\[Download \x60libtraining_rooms\.nro\x60\]\(https?://[^\s)]+\)\s+·\s+"
        r"\[Install\]\(https?://[^\s)]+/getting-started\.html#installing\)\s+·\s+\S.*"
    )
    if (not rest or not download_install.fullmatch(rest[0][1])
            or len(clean_lines[rest[0][0]].strip()) != len(rest[0][1])):
        fail("shape", rest[0][0] if rest else first_table, "use one Download · Install · requirements line")
    if not 1 <= sum(sentence_count(block) for _, block in rest[1:]) <= 2:
        fail("shape", rest[1][0] if len(rest) > 1 else details, "give testing context in one or two sentences")

    visible, total = word_counts(text)
    limit = 150 if replaced else 200
    if visible > limit:
        fail("budget", 0, f"{visible} visible words (at most {limit})")
    if total > 900:
        fail("budget", 0, f"{total} words overall (at most 900)")
    return sorted(problems, key=lambda problem: problem[1])


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("body", type=Path)
    parser.add_argument("--replaced", action="store_true", help="enforce the replaced pre-release rules")
    parser.add_argument("--counts-only", action="store_true", help="report counts without validating the body")
    args = parser.parse_args()
    try:
        text = args.body.read_text(encoding="utf-8")
    except (OSError, UnicodeError) as error:
        print(f"input {args.body}:1: {error}", file=sys.stderr)
        return 1
    if not args.counts_only:
        problems = validate(text, Path.cwd(), args.replaced)
        if problems:
            for rule, line, message in problems:
                print(f"{rule} {args.body}:{line}: {message}", file=sys.stderr)
            return 1
    visible, total = word_counts(text)
    print(f"{args.body}: {visible} visible words, {total} total words")
    return 0


if __name__ == "__main__":
    sys.exit(main())
