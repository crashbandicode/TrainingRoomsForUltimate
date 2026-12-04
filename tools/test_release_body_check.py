"""Seeded failures for release_body_check.py, with no network or codec tools."""

import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest
import zlib

sys.path.insert(0, str(Path(__file__).resolve().parent))
from release_body_check import (CHANGELOG, DETAILS, FORGE, FORGE_MEDIA, MAIN_MEDIA, MAIN_PREVIEWS,
                                sentence_count, validate, word_counts)


DOCS = FORGE + "src/branch/main/docs/"
PAGES_MEDIA = "https://crashbandicode.github.io/TrainingRoomsForUltimate/docs/media/"


def git(root, *args):
    env = {name: value for name, value in os.environ.items() if not name.startswith("GIT_")}
    env["GIT_CONFIG_NOSYSTEM"] = "1"
    env["GIT_CONFIG_GLOBAL"] = os.devnull
    return subprocess.run(
        ["git", "-C", str(root), "-c", "core.hooksPath=.git/no-hooks", *args],
        env=env, check=True, encoding="utf-8", capture_output=True, timeout=10,
    ).stdout.strip()


def riff(name, payload):
    return struct.pack("<4sI", name, len(payload)) + payload + (b"\0" if len(payload) % 2 else b"")


def uint24(value):
    return value.to_bytes(3, "little")


def animation(width=480, duration=100, count=40, loop=0, image=True):
    """Build a RIFF fixture with a plausible animated container, without a codec."""
    frame_data = riff(b"VP8L", b"\x2f" + b"\x00" * 4) if image else b""
    frame = b"\0" * 12 + uint24(duration) + b"\0" + frame_data
    canvas = riff(b"VP8X", b"\x02\0\0\0" + uint24(width - 1) + uint24(269))
    animation_header = riff(b"ANIM", b"\0" * 4 + struct.pack("<H", loop))
    return riff(b"RIFF", b"WEBP" + canvas + animation_header + riff(b"ANMF", frame) * count)


def png(alpha=0, width=1):
    def chunk(kind, payload):
        return struct.pack(">I4s", len(payload), kind) + payload + struct.pack(">I", zlib.crc32(kind + payload))

    header = struct.pack(">IIBBBBB", width, 1, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(
        b"IDAT", zlib.compress(bytes([0, 0, 0, 0, alpha])),
    ) + chunk(b"IEND", b"")


class ReleaseBodyCheck(unittest.TestCase):
    def setUp(self):
        root = tempfile.TemporaryDirectory()
        self.addCleanup(root.cleanup)
        self.root = Path(root.name)
        self.media = self.root / "docs/media"
        self.previews = self.media / "previews"
        self.previews.mkdir(parents=True)
        self.clip = self.media / "example.mp4"
        self.preview = self.previews / "example.webp"
        self.blank = self.previews / "blank.png"
        self.clip.write_bytes(b"committed clip bytes")
        self.preview.write_bytes(animation())
        self.blank.write_bytes(png())
        git(self.root, "init", "--quiet", "--object-format=sha1")
        self.guide = self.root / "docs/guide/getting-started.md"
        self.guide.parent.mkdir()
        self.guide.write_text('## Requirements\n\n## Installing\n\n## Setup & safety\n\n<a id="old-setup"></a>\n', encoding="utf-8", newline="\n")
        git(self.root, "add", "docs/media", "docs/guide/getting-started.md")
        git(self.root, "-c", "user.name=Fixture", "-c", "user.email=fixture@example.com", "commit", "-qm", "fixture")
        self.blob = git(self.root, "rev-parse", "HEAD:docs/media/example.mp4")
        git(self.root, "update-ref", "refs/remotes/origin/main", "HEAD")
        git(self.root, "tag", "v0.4.0")
        git(self.root, "tag", "v0.3.0")
        self.body = (
            f'<video src="{FORGE_MEDIA}{self.blob}" autoplay controls></video>\n'
            f'<a href="{MAIN_MEDIA}example.mp4"><picture><source media="(min-width: 1px)" '
            f'srcset="{MAIN_PREVIEWS}example.webp"><img src="{MAIN_PREVIEWS}blank.png" '
            'alt="Watch: player chooses a hitbox"></picture></a>\n\n'
            '*Pick any eligible hitbox.*\n\n'
            'Version v0.4.0 adds hitbox selection.\n\n'
            f'[Download \x60libtraining_rooms.nro\x60]({FORGE}releases/download/v0.4.0/libtraining_rooms.nro) · '
            f'Needs [Smash 13.0.5]({DOCS}guide/getting-started.md#requirements).\n\n'
            '### Install\n\n'
            '| Step | What to do |\n'
            '| --- | --- |\n'
            '| Copy | Put the NRO in the Skyline plugins folder. |\n\n'
            'The developer played build 2a8eeffc on Switch. Villager was checked in Eden.\n\n'
            f'{CHANGELOG}\n\n'
            '| New | What you can do |\n'
            '| --- | --- |\n'
            f'| Hitbox chooser | [Watch the cursor]({DOCS}media/example.mp4). |\n'
            '| Placement cursor | Place targets on solid stage. |\n\n'
            '</details>\n\n'
            f'{DETAILS}\n\n'
            '| Test | Result |\n'
            '| --- | --- |\n'
            '| Smoke boot | Passed in Eden. |\n\n'
            'A limitation is covered in the guide.\n\n'
            '</details>\n'
        )

    def assert_rule(self, broken, rule, text="", replaced=False):
        problems = validate(broken, self.root, replaced)
        self.assertTrue(any(found == rule and text in message for found, _, message in problems), problems)

    def test_valid_body(self):
        self.assertEqual(validate(self.body, self.root), [])
        anchored = self.body.replace("| Hitbox chooser", '| <a id="selector"></a>Hitbox chooser')
        headed = anchored.replace("| Test |", "## Test results\n\n| Test |")
        self.assertEqual(validate(headed, self.root), [])
        separate = self.body.replace("on Switch. Villager", "on Switch.\n\nVillager")
        self.assertEqual(validate(separate, self.root), [])

    def test_lead_format(self):
        cases = [
            ("leading blank", "\n" + self.body),
            ("video src", self.body.replace(FORGE_MEDIA, PAGES_MEDIA)),
            ("Pages clip in picture", self.body.replace(f'href="{MAIN_MEDIA}', f'href="{PAGES_MEDIA}', 1)),
            ("Pages preview source", self.body.replace(MAIN_PREVIEWS, PAGES_MEDIA + "previews/", 1)),
            ("autoplay", self.body.replace(" autoplay", "")),
            ("controls", self.body.replace(" controls", "")),
            ("empty video", self.body.replace("></video>", ">caption</video>")),
            ("linked clip", self.body.replace("example.mp4", "example.mov", 1)),
            ("exact source", self.body.replace("(min-width: 1px)", "(min-width: 2px)")),
            ("same WebP basename", self.body.replace("example.webp", "other.webp")),
            ("exact fallback", self.body.replace("blank.png", "blank.webp")),
            ("unscaled fallback", self.body.replace("<img ", '<img width="1" ')),
            ("watch alt", self.body.replace('alt="Watch: player chooses a hitbox"', 'alt=""')),
            ("another video", self.body.replace("A limitation", "<VIDEO></VIDEO>\n\nA limitation")),
        ]
        for name, broken in cases:
            with self.subTest(name=name):
                self.assert_rule(broken, "lead")

    def test_lead_main_files(self):
        for filename in ("example.webp", "blank.png"):
            with self.subTest(missing=filename):
                git(self.root, "rm", "--cached", f"docs/media/previews/{filename}")
                git(self.root, "-c", "user.name=Fixture", "-c", "user.email=fixture@example.com",
                    "commit", "-qm", f"remove {filename}")
                git(self.root, "update-ref", "refs/remotes/origin/main", "HEAD")
                self.assertTrue((self.previews / filename).is_file())
                self.assert_rule(self.body, "lead", f"{filename} is missing as a regular file on main")
                git(self.root, "reset", "--mixed", "refs/tags/v0.4.0")
                git(self.root, "update-ref", "refs/remotes/origin/main", "HEAD")

    def test_clip_identity(self):
        self.assert_rule(self.body.replace(self.blob, "a" * 40), "clip", "has blob")
        self.clip.unlink()
        self.assertEqual(validate(self.body, self.root), [])  # sparse working tree
        self.clip.write_bytes(b"temporarily changed clip bytes")
        self.assert_rule(self.body, "clip", "working-tree clip")
        (self.media / "renamed.mp4").write_bytes(b"committed clip bytes")
        git(self.root, "add", "docs/media/renamed.mp4")
        self.preview.rename(self.previews / "renamed.webp")
        broken = self.body.replace("example.mp4", "renamed.mp4").replace("example.webp", "renamed.webp")
        self.assert_rule(broken, "clip", "not a committed MP4")

    def test_preview(self):
        cases = [
            ("bad RIFF", b"not RIFF", "RIFF file"),
            ("static", animation().replace(b"\x02\0\0\0", b"\0\0\0\0", 1), "animated"),
            ("width", animation(width=479), "width"),
            ("short", animation(count=39), "4–6 seconds"),
            ("long", animation(count=61), "4–6 seconds"),
            ("fps", animation(duration=125, count=32), "10 frames per second"),
            ("loop", animation(loop=1), "loop indefinitely"),
            ("size", b" " * 1_000_001, "exceeds 1 MB"),
            ("image payload", animation(image=False), "contain an image"),
            ("duration", animation(duration=0), "duration must be positive"),
        ]
        for name, preview, expected in cases:
            with self.subTest(name=name):
                self.preview.write_bytes(preview)
                self.assert_rule(self.body, "preview", expected)
        self.preview.unlink()
        self.assert_rule(self.body, "preview", "example.webp")

    def test_blank(self):
        for name, blank, expected in [
            ("not PNG", b"not a PNG", "must be a PNG"),
            ("size", png(width=2), "1×1"),
            ("alpha", png(alpha=1), "fully transparent"),
            ("truncated", png()[:-1], "length or checksum"),
        ]:
            with self.subTest(name=name):
                self.blank.write_bytes(blank)
                self.assert_rule(self.body, "preview", expected)
        self.blank.unlink()
        self.assert_rule(self.body, "preview", "blank.png")

    def test_body_shape(self):
        cases = [
            ("caption", self.body.replace("*Pick any eligible hitbox.*", "Pick any eligible hitbox.")),
            ("intro", self.body.replace("adds hitbox selection.", "adds hitbox selection. Play now. Try it.")),
            ("long intro", self.body.replace("adds hitbox selection.", "adds hitbox selection" + " word" * 41 + ".")),
            ("download", self.body.replace("[Download", "[Get")),
            ("requirements anchor", self.body.replace("#requirements", "#installing")),
            ("requirements wrap", self.body.replace(" · Needs", " ·\nNeeds")),
            ("install heading", self.body.replace("### Install", "### Copy")),
            ("install header", self.body.replace("| Step |", "| Action |")),
            ("install outside", self.body.replace("### Install", CHANGELOG + "\n\n### Install")),
            ("testing", self.body.replace("The developer played build 2a8eeffc on Switch. Villager was checked in Eden.\n", "")),
            ("changelog header", self.body.replace("| New |", "| Change |")),
            ("divider", self.body.replace("| --- | --- |", "| :--- | --- |", 1)),
            ("empty changelog table", self.body.replace(f"| Hitbox chooser | [Watch the cursor]({DOCS}media/example.mp4). |\n", "").
             replace("| Placement cursor | Place targets on solid stage. |\n", "")),
            ("extra changelog table", self.body.replace("| Placement cursor | Place targets on solid stage. |",
             "| Placement cursor | Place targets on solid stage. |\n\n| New | What you can do |\n| --- | --- |\n| Extra | Table |")),
            ("blank row", self.body.replace("Place targets on solid stage.", "")),
            ("extra column", self.body.replace("Place targets on solid stage. |", "Place targets on solid stage. | No |")),
            ("summary", self.body.replace("Tests, file and known limits", "More")),
            ("missing changelog", self.body.replace(CHANGELOG, "")),
            ("wrong opening order", self.body.replace(CHANGELOG, DETAILS)),
            ("nested details", self.body.replace("A limitation", DETAILS + "\nA limitation")),
            ("details open", self.body.replace("<details>", "<details open>")),
            ("details blank", self.body.replace(f"{DETAILS}\n\n", f"{DETAILS}\n")),
            ("details end", self.body.replace("</details>", "")),
            ("after details", self.body + "\nMore paragraphs.\n"),
        ]
        for name, broken in cases:
            with self.subTest(name=name):
                self.assert_rule(broken, "shape")

    def test_replaced(self):
        self.assert_rule(self.body, "replaced", "one visible line", replaced=True)
        line = f"Replaced by [v0.5.0]({FORGE}releases/tag/v0.5.0)."
        replaced = self.body.replace(CHANGELOG, line + "\n\n" + CHANGELOG)
        self.assertEqual(validate(replaced, self.root, replaced=True), [])
        self.assert_rule(replaced, "replaced", "pass --replaced")
        self.assert_rule(replaced.replace("releases/tag/v0.5.0", "releases/tag/v0.6.0"),
                         "replaced", replaced=True)
        inside = self.body.replace(DETAILS + "\n\n", DETAILS + "\n\n" + line + "\n\n")
        self.assert_rule(inside, "replaced", "one visible line", replaced=True)

    def test_links(self):
        for link in ["[guide](./guide.md)", "[guide](#installing)", "[guide](//example.com/guide)",
                     "[guide](https:///guide)", "[guide](javascript:alert(1))", "![clip](/doc/pic.png)",
                     "[guide][ref]\n\n[ref]: guide.md", "[guide][ref]", "[guide](broken",
                     "<a href=guide.md>guide</a>", '<source srcset="https://example.com/a 1x, b 2x">',
                     '<video poster="preview.png"></video>']:
            with self.subTest(link=link):
                self.assert_rule(self.body.replace("A limitation is covered in the guide.", link), "link")
        absolute = self.body.replace("A limitation is covered in the guide.", "[Guide][ref]\n\n[ref]: https://example.com/guide")
        self.assertEqual(validate(absolute, self.root), [])

    def test_forge_links(self):
        detail = "A limitation is covered in the guide."
        for destination in [
            f"[Guide]({PAGES_MEDIA}example.mp4)",
            "[Mirror](https://github.com/CrashBandicode/TrainingRoomsForUltimate)",
            "<https://github.com/crashbandicode>",
            "See https://crashbandicode.github.io/guide.",
            '<a href="https://github.com/crashbandicode/TrainingRoomsForUltimate">Mirror</a>',
            "[Guide][ref]\n\n[ref]: https://crashbandicode.github.io/guide",
            f"[Missing file]({DOCS}guide/missing.md#installing)",
            f"[Missing heading]({DOCS}guide/getting-started.md#no-such-heading)",
            f"[Directory]({DOCS}guide)",
            f"[Web route]({FORGE}raw/branch/main/docs/media/example.mp4)",
        ]:
            with self.subTest(link=destination):
                broken = self.body.replace(detail, destination)
                self.assert_rule(broken, "forge")
        pages_lead = self.body.replace(MAIN_PREVIEWS, PAGES_MEDIA + "previews/")
        self.assert_rule(pages_lead, "forge", "Forgejo URL")
        literal = self.body.replace(detail, "Old address: " + chr(96) + "crashbandicode.github.io" + chr(96) + ".")
        self.assert_rule(literal, "forge", "Forgejo URL")

        for ends in ("#setup-safety", "#old-setup", ""):
            absolute = f"[Guide]({DOCS}guide/getting-started.md{ends})"
            self.assertEqual(validate(self.body.replace(detail, absolute), self.root), [])
        upstream = "[Atmosphère](https://github.com/Atmosphere-NX/Atmosphere)"
        self.assertEqual(validate(self.body.replace(detail, upstream), self.root), [])

        # A new working-tree heading is not evidence that main exposes the anchor.
        self.guide.write_text("## Installing\n\n## New heading\n", encoding="utf-8", newline="\n")
        broken = self.body.replace(detail, f"[Guide]({DOCS}guide/getting-started.md#new-heading)")
        self.assert_rule(broken, "forge", "anchor #new-heading")

    def test_forge_history_refs(self):
        link = f"[Guide]({FORGE}src/tag/v0.4.0/docs/guide/getting-started.md#old-setup)"
        body = self.body.replace("A limitation is covered in the guide.", link)
        self.assert_rule(body, "forge", "replaced pre-release")
        replaced = body.replace(CHANGELOG, f"Replaced by [v0.5.0]({FORGE}releases/tag/v0.5.0).\n\n" + CHANGELOG)
        self.assertEqual(validate(replaced, self.root, replaced=True), [])
        self.assert_rule(replaced.replace("/src/tag/v0.4.0", "/src/tag/v0.3.0"),
                         "forge", "own tag", replaced=True)
        self.assert_rule(replaced.replace("#old-setup", "#missing"), "forge", "anchor #missing", replaced=True)
        commit = git(self.root, "rev-parse", "HEAD")
        archive = body.replace("/src/tag/v0.4.0", f"/src/commit/{commit}")
        self.assertEqual(validate(archive, self.root), [])
        self.assert_rule(archive.replace(commit, "f" * 40), "forge", "source ref")

    def test_readability_limits(self):
        cap = self.body.replace("Pick any eligible hitbox.", "w" * 60)
        self.assertEqual(validate(cap, self.root), [])
        self.assert_rule(cap.replace("w" * 60, "w" * 61), "readable", "60 visible characters")
        enough = " ".join(["word"] * 15)
        clean = self.body.replace("Passed in Eden.", enough)
        self.assertEqual(validate(clean, self.root), [])
        self.assert_rule(clean.replace(enough, enough + " extra"), "readable", "table cell")
        single_column = self.body.replace(
            "A limitation is covered in the guide.", f"| Limit |\n| --- |\n| {enough} extra |",
        )
        self.assert_rule(single_column, "readable", "table cell")
        detail = "A limitation is covered in the guide."
        guide = "See Mr. Game & Watch, R.O.B. and \x60libtraining_rooms.nro\x60. The build is v0.4.0-rc.12."
        self.assertEqual(sentence_count(guide), 2)
        self.assertEqual(validate(self.body.replace(detail, guide), self.root), [])
        self.assert_rule(self.body.replace(detail, guide + " Keep training."), "readable", "two sentences")
        self.assert_rule(self.body.replace(detail, "- " + guide + " Keep training."), "readable", "two sentences")
        self.assert_rule(self.body.replace(detail, 'One. Two?" Three!'), "readable", "two sentences")

    def test_word_budgets(self):
        base_open, base_total = word_counts(self.body)
        for allowed in (250, 251):
            expanded = self.body.replace("checked in Eden.", "checked in Eden" + " word" * (allowed - base_open) + ".")
            self.assertEqual(word_counts(expanded)[0], allowed)
            if allowed == 250:
                self.assertEqual(validate(expanded, self.root), [])
            else:
                self.assert_rule(expanded, "budget", "251 visible words")
        for allowed in (900, 901):
            expanded = self.body.replace("A limitation", "word " * (allowed - base_total) + "A limitation")
            self.assertEqual(word_counts(expanded)[1], allowed)
            if allowed == 900:
                self.assertEqual(validate(expanded, self.root), [])
            else:
                self.assert_rule(expanded, "budget", "901 words overall")

        replaced = self.body.replace(CHANGELOG, f"Replaced by [v0.5.0]({FORGE}releases/tag/v0.5.0).\n\n" + CHANGELOG)
        for allowed in (200, 201):
            expanded = replaced.replace("checked in Eden.", "checked in Eden" + " word" * (allowed - word_counts(replaced)[0]) + ".")
            self.assertEqual(word_counts(expanded)[0], allowed)
            if allowed == 200:
                self.assertEqual(validate(expanded, self.root, replaced=True), [])
            else:
                self.assert_rule(expanded, "budget", "201 visible words", replaced=True)

    def test_counts_for_old_bodies(self):
        text = (
            "## Two words\n\n"
            "Name | Description\n--- | ---\n"
            "Feature | [See docs](https://example.com/tutorial)\n\n"
            "![unshown alt words](https://example.com/x.png)\n"
            " *A caption*  \n\n"
            "<!-- invisible words -->\n"
            "<details><summary>More tests</summary>\n"
            "Run in Eden.\n</details>\n"
        )
        self.assertEqual(word_counts(text), (11, 14))

    def test_cli_status_and_counts(self):
        path = self.root / "body.md"
        checker = Path(__file__).with_name("release_body_check.py")

        def run(*args):
            return subprocess.run(
                [sys.executable, "-I", "-B", str(checker), str(path), *args],
                cwd=self.root, capture_output=True, encoding="utf-8", timeout=10,
            )

        path.write_text(self.body, encoding="utf-8", newline="\n")
        self.assertEqual(run().returncode, 0)
        invalid = run("--replaced")
        self.assertEqual(invalid.returncode, 1)
        self.assertIn("replaced", invalid.stderr)
        path.write_text("Two words.", encoding="utf-8", newline="\n")
        counted = run("--counts-only")
        self.assertEqual(counted.returncode, 0)
        self.assertIn("2 visible words, 2 total words", counted.stdout)
        path.unlink()
        self.assertEqual(run().returncode, 1)


if __name__ == "__main__":
    unittest.main()
