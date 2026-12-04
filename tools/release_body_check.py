"""Offline limits for the canonical TrainingRooms release body.

Run from the repository with python3 -I tools/release_body_check.py BODY [--replaced].
Use --counts-only to report visible and total words in an older body without validating it.
Exit 0 means clean; exit 1 means the body or a required file failed a check.

Rules (each diagnostic reports its rule name and the body line):
  lead        The first two lines are the exact Forgejo video and picture markup,
              with one shared clip name and no other video embeds. The clip and both
              picture files exist on main, and the clip matches the video blob.
  clip        The linked MP4 exists as a regular blob in HEAD under docs/media/. Its blob
              ID is the video src ID and its working-tree copy, when present, matches.
  preview     The matching WebP is animated, loops, is 480 px wide, lasts 4–6 seconds
              at an average of at least 10 frames/sec, and is at most 1,000,000 bytes.
              The PNG fallback must contain one fully transparent pixel.
  shape       An italic caption, 1–2 intro sentences (at most 40 words), the Forgejo
              Download and requirements line, a visible ### Install with one Step table,
              and 1–2 testing sentences, in order. Exact, closed Changelog and Tests,
              file and known limits details follow in that order. A single New table
              begins the Changelog. The tests block contains the supporting details.
  replaced    Name the replacement in one visible "Replaced by [tag](Forgejo URL)."
              line after the install table. Use --replaced for superseded pre-releases.
  budget      At most 250 visible words (200 when replaced), at most 900 overall. Count
              visible labels, headings and captions, excluding URLs, image alt text
              and formatting. Both closed details summaries count as visible.
  readable    At most 15 words per table cell, 60 characters per italic caption, and
              two sentences per paragraph or individual list item.
  link        Markdown and HTML link destinations must be absolute HTTP(S) URLs.
  forge       Keep project links on Forgejo. Neither crashbandicode.github.io nor
              github.com/crashbandicode may appear anywhere in the release text.
              Check project source URLs against their Git ref and file,
              and Markdown fragments against Forgejo heading slugs and explicit IDs.
              Use Forgejo release URLs for downloads and release pages. Release assets
              are checked at publication because this tool runs offline before tagging.

The encoding check reads container metadata and verifies the PNG pixel. Review the
preview content, release-specific install steps, changelog coverage and test claims.
"""

import argparse
from html import unescape
from html.parser import HTMLParser
from pathlib import Path
import re
import struct
import subprocess
from urllib.parse import unquote, urlsplit
import zlib

import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from docs_check import (CODE_SPAN, anchors_of, line_of, line_starts, mask_blocks,
                        mask_inline_code, parse_destination, parse_links)


FORGE = "https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/"
FORGE_HOST = "git.syntaxbyexample.com"
PROJECT_PATH = "/intpa/TrainingRoomsForUltimate/"
FORGE_MEDIA = FORGE + "media/blob/"
SOURCE_URL = re.compile(r"src/(branch/main|tag/v[\w.-]+|commit/[0-9a-f]{40})(?:/(.+))?")
RELEASE_URL = re.compile(r"releases/(?:tag/v[\w.+-]+|download/v[\w.+-]+/[^/]+)")
BARE_URL = re.compile(r'''https?://[^\s<>"'\x60\]]+''', re.I)
MAIN_MEDIA = FORGE + "src/branch/main/docs/media/"
MAIN_PREVIEWS = FORGE + "raw/branch/main/docs/media/previews/"
RAW_PREVIEW = re.compile(r"raw/branch/main/(docs/media/previews/(?:[A-Za-z0-9_-][A-Za-z0-9_.-]*\.webp|blank\.png))")
FORBIDDEN_ADDRESS = re.compile(
    r"(?<![\w.-])(?:crashbandicode\.github\.io|github\.com/crashbandicode)(?![\w.-])", re.I
)
VIDEO = re.compile(rf'<video src="{re.escape(FORGE_MEDIA)}([0-9a-f]{{40}})" autoplay controls></video>')
PICTURE = re.compile(
    rf'<a href="{re.escape(MAIN_MEDIA)}([A-Za-z0-9_-][A-Za-z0-9_.-]*)\.mp4">'
    rf'<picture><source media="\(min-width: 1px\)" srcset="{re.escape(MAIN_PREVIEWS)}\1\.webp">'
    rf'<img src="{re.escape(MAIN_PREVIEWS)}blank\.png" alt="Watch: [^"<>\r\n]+"></picture></a>'
)
CHANGELOG = '<details><summary>Changelog</summary>'
DETAILS = '<details><summary>Tests, file and known limits</summary>'
DETAILS_TAG = re.compile(r"</?(?:details|summary)(?=[\s/>])", re.I)
OTHER_VIDEO = re.compile(r"</?video(?=[\s/>])", re.I)
TABLE_HEADER = "| New | What you can do |"
INSTALL_HEADER = "| Step | What to do |"
DOWNLOAD_LINE = re.compile(
    rf"\[Download \x60libtraining_rooms\.nro\x60\]\({re.escape(FORGE)}"
    r"releases/download/(?P<tag>v[\w.+-]+)/libtraining_rooms\.nro\) · "
    rf"\S.*\]\({re.escape(FORGE)}src/branch/main/docs/guide/"
    r"getting-started\.md#requirements\)[.!]?(?: .+)?"
)
REPLACEMENT = re.compile(
    rf"Replaced by \[(v[\w.+-]+)\]\({re.escape(FORGE)}releases/tag/\1\)\."
)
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
        ["git", "-C", str(root), *args], capture_output=True, encoding="utf-8",
        timeout=15, check=True,
    ).stdout.rstrip("\n")


def main_commit(root):
    try:
        return git(root, "rev-parse", "--verify", "refs/remotes/origin/main^{commit}")
    except subprocess.CalledProcessError:
        return git(root, "rev-parse", "--verify", "refs/heads/main^{commit}")


def file_blob(root, ref, path):
    entry = git(root, "ls-tree", ref, "--", path)
    match = re.fullmatch(rf"100(?:644|755) blob ([0-9a-f]{{40}})\t{re.escape(path)}", entry)
    return match[1] if match else None


def check_main_picture(root, stem, blob):
    main = main_commit(root)
    clip = f"docs/media/{stem}.mp4"
    for path in (clip, f"docs/media/previews/{stem}.webp", "docs/media/previews/blank.png"):
        found = file_blob(root, main, path)
        if found is None:
            raise ValueError(f"{path} is missing as a regular file on main")
        if path == clip and blob and found != blob:
            raise ValueError(f"{path} on main has blob {found}, not {blob}")


def check_clip(root, stem, blob):
    rel = f"docs/media/{stem}.mp4"
    found = file_blob(root, "HEAD", rel)
    if not found:
        raise ValueError(f"{rel} is not a committed MP4 file in HEAD")
    if found != blob:
        raise ValueError(f"the lead MP4 {rel} has blob {found}, not {blob}")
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


def bare_urls(text, destinations):
    # Markdown renderers also link plain URLs and angle-bracket autolinks.
    starts = line_starts(text)
    known = {}
    for line, target in destinations:
        known.setdefault(line, set()).add(target)
    for match in BARE_URL.finditer(text):
        line = line_of(starts, match.start())
        url = match[0].rstrip(".,;:!?)")
        if url and not any(target.startswith(url) for target in known.get(line, ())):
            yield line, url


def verify_source(root, ref, path, fragment, release_tag, replaced):
    if ref == "branch/main":
        ref = main_commit(root)
    elif ref.startswith("tag/"):
        if path and (not replaced or ref[4:] != release_tag):
            raise ValueError("only a replaced pre-release may pin a source file to its own tag")
        ref = f"refs/tags/{ref[4:]}"
    else:
        ref = ref.removeprefix("commit/")

    commit = git(root, "rev-parse", "--verify", f"{ref}^{{commit}}")
    if path:
        if (not path.startswith("docs/") or any(part in ("", ".", "..") for part in path.split("/"))
                or re.search(r"[\\:\x00-\x1f]", path)):
            raise ValueError("source links must name a file under docs/")
        if git(root, "cat-file", "-t", f"{commit}:{path}") != "blob":
            raise ValueError("source link must name a file")
    if fragment and (not path or not path.endswith(".md") or
                     fragment not in anchors_of(git(root, "show", f"{commit}:{path}"))):
        raise ValueError(f"anchor #{fragment} is missing at that ref")


def verify_forge(root, url, release_tag, replaced):
    parts = urlsplit(unescape(url))
    host = parts.hostname.rstrip(".")
    path = unquote(parts.path)
    if (host == "crashbandicode.github.io"
            or host in ("github.com", "www.github.com") and path.strip("/").split("/")[0].casefold() == "crashbandicode"):
        raise ValueError("use a Forgejo URL for project links")
    if host != FORGE_HOST or not (
        path.casefold().startswith(PROJECT_PATH.casefold())
        or path.casefold() == PROJECT_PATH.rstrip("/").casefold()
    ):
        return
    if not url.startswith(FORGE) or parts.query:
        raise ValueError("use the canonical HTTPS Forgejo URL")
    route = path.removeprefix(PROJECT_PATH)
    if RELEASE_URL.fullmatch(route) and not parts.fragment:
        return
    if (preview := RAW_PREVIEW.fullmatch(route)) and not parts.fragment:
        if file_blob(root, main_commit(root), preview[1]) is None:
            raise ValueError(f"{preview[1]} is missing as a regular file on main")
        return
    source = SOURCE_URL.fullmatch(route)
    if not source:
        raise ValueError("use a Forgejo source, release tag or release download URL")
    verify_source(root, source[1], source[2], unquote(parts.fragment), release_tag, replaced)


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


def check_details(lines, plain):
    markers = (CHANGELOG, "</details>", DETAILS, "</details>")
    tags = [index for index, line in enumerate(lines) if line in markers]
    if tuple(lines[index] for index in tags) != markers or len(DETAILS_TAG.findall(plain)) != 8:
        raise ValueError("use exactly the closed Changelog and Tests, file and known limits blocks, in that order")
    change, change_end, tests, tests_end = tags
    if (not change or any(lines[index].strip() for index in
                          (change - 1, change + 1, change_end - 1, tests - 1, tests + 1, tests_end - 1))
            or change_end + 2 != tests or not any(line.strip() for line in lines[tests + 1:tests_end])
            or any(line.strip() for line in lines[tests_end + 1:])):
        raise ValueError("surround the details blocks and their nonempty Markdown contents with blank lines")
    return change, change_end


def check_shape(lines, plain, tables, replaced, fail):
    try:
        change, change_end = check_details(lines, plain)
    except ValueError as error:
        fail("shape", 0, str(error))
        return
    visible_tables = [index for index in tables if index < change]
    change_tables = [index for index in tables if change < index < change_end]
    for found, heading, location in (
        (visible_tables, INSTALL_HEADER, 0),
        (change_tables, TABLE_HEADER, change + 2),
    ):
        if (len(found) != 1 or lines[found[0]] != heading or lines[found[0] + 1] != TABLE_DIVIDER
                or tables[found[0]] <= found[0] + 2):
            fail("shape", location, f"use one nonempty {heading} table with its canonical divider")
            return
        for index in range(found[0] + 2, tables[found[0]]):
            cells = table_cells(lines[index])
            if len(cells) != 2 or not all(map(words, cells)):
                fail("shape", index, "each install or changelog row needs two nonempty cells")

    new = change_tables[0]
    if new != change + 2 or tables[new] > change_end:
        fail("shape", change, "start the Changelog with the New table")
    install = visible_tables[0]
    install_heading = install - 2
    if (install_heading < 7 or lines[install_heading] != "### Install"
            or lines[install - 1].strip() or lines[install_heading - 1].strip()):
        fail("shape", install, "put ### Install and a blank line before the Step table")
        return

    before_install = prose_blocks(lines[5:install_heading], {})
    if len(before_install) != 2:
        fail("shape", 5, "put the intro and Download line before ### Install")
    else:
        (intro_index, intro), (download_index, download) = before_install
        if not 1 <= sentence_count(intro) <= 2 or words(intro) > 40:
            fail("shape", intro_index + 5, "introduce the release in one or two sentences and at most 40 words")
        if (not DOWNLOAD_LINE.fullmatch(download)
                or lines[download_index + 5] != download):
            fail("shape", download_index + 5, "use one Forgejo Download line and link to the guide requirements")

    end = tables[install]
    test_blocks = prose_blocks(lines[end:change], {})
    marked = [(index, block) for index, block in test_blocks if block.startswith("Replaced by ")]
    if replaced and (len(marked) != 1 or not REPLACEMENT.fullmatch(marked[0][1])):
        fail("replaced", end, "include one visible line: Replaced by [tag](matching Forgejo release URL).")
    if not replaced and marked:
        fail("replaced", end + marked[0][0], "pass --replaced for a release with a Replaced by line")
    context = [block for index, block in test_blocks if (index, block) not in marked]
    if not 1 <= sum(map(sentence_count, context)) <= 2:
        fail("shape", end, "give testing context after the install table in one or two sentences")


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
        fail("lead", 1, "second line must use the Forgejo clip, matching WebP and exact blank image URLs")
    plain = mask_blocks(text)
    clean_lines = plain.splitlines()
    for index, line in enumerate(mask_inline_code(plain).splitlines()[1:], 1):
        if OTHER_VIDEO.search(line):
            fail("lead", index, "only the lead line may embed a video")
    if picture:
        stem = picture[1]
        try:
            check_main_picture(root, stem, video[1] if video else None)
        except ValueError as error:
            fail("lead", 1, str(error))
        except (OSError, subprocess.SubprocessError):
            fail("lead", 1, "cannot verify picture files at main")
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
    release_tag = re.search(
        rf"\[Download \x60libtraining_rooms\.nro\x60\]\({re.escape(FORGE)}releases/download/([^/]+)/",
        plain,
    )
    for number, target in sorted(destinations | set(bare_urls(mask_inline_code(plain), destinations))):
        if (number == 1 and video) or not absolute(target):
            continue
        try:
            verify_forge(root, target, release_tag[1] if release_tag else None, replaced)
        except ValueError as error:
            fail("forge", number - 1, f"{target}: {error}")
        except (OSError, subprocess.SubprocessError):
            fail("forge", number - 1, f"{target}: the source ref or file does not exist in this repository")
    forge_lines = {line for rule, line, _ in problems if rule == "forge"}
    for number, line in enumerate(lines, 1):
        if number not in forge_lines and FORBIDDEN_ADDRESS.search(unquote(unescape(line))):
            fail("forge", number - 1, "use a Forgejo URL for project links")
    for number, snippet in parsed.bad:
        fail("link", number - 1, f"malformed Markdown link {snippet!r}")
    for number, label in parsed.refs:
        if label and label not in parsed.defs:
            fail("link", number - 1, f"undefined Markdown reference {label!r}")

    tables = table_rows(clean_lines)
    check_shape(clean_lines, mask_inline_code(plain), tables, replaced, fail)
    for begin, end in tables.items():
        for index in (begin, *range(begin + 2, end)):
            for cell in table_cells(clean_lines[index]):
                count = words(cell)
                if count > 15:
                    fail("readable", index, f"table cell has {count} words (at most 15)")

    if (len(lines) < 5 or lines[2].strip() or lines[4].strip()
            or not CAPTION.fullmatch(lines[3])):
        fail("shape", 2, "place an italic, single-line caption between blank lines immediately after the lead")
    for index, line in enumerate(clean_lines):
        if (caption := CAPTION.fullmatch(line.strip())) and len(shown(caption[1])) > 60:
            fail("readable", index, "caption has more than 60 visible characters")
    for index, block in prose_blocks(["", "", *clean_lines[2:]], tables):
        if sentence_count(block) > 2:
            fail("readable", index, "paragraph or list item has more than two sentences")

    visible, total = word_counts(text)
    limit = 200 if replaced else 250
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
