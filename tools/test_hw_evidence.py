"""CLI self-tests for tools/hw_evidence.py (run with python3 -I)."""

import pathlib
import subprocess
import sys
import tempfile
import unittest


TOOL = pathlib.Path(__file__).with_name("hw_evidence.py").resolve()

# Literal hardware evidence v1 renderer output from GOLDEN-LINES.txt.
GOLDEN = (
    b"38420 hw=1 path=form.palette build=28a9025a role=cpu kind=08 costume=06 from=03\n",
    b"38420 hw=1 path=form.palette build=28a9025a role=p1 kind=4b costume=06 from=02\n",
    b"38420 hw=1 path=ic.refresh build=28a9025a role=cpu costume=07 target=pair\n",
    b"38420 hw=1 path=ic.refresh build=28a9025a role=p1 costume=06 target=solo\n",
)
GOLDEN_ROWS = [
    "| form.palette | role=cpu kind=08 costume=06 from=03 | #113 | 28a9025a | 1 | 38420 |",
    "| form.palette | role=p1 kind=4b costume=06 from=02 | #113 | 28a9025a | 1 | 38420 |",
    "| ic.refresh | role=cpu costume=07 target=pair | Solo with a Nana-led costume (v0.4.1) | 28a9025a | 1 | 38420 |",
    "| ic.refresh | role=p1 costume=06 target=solo | Solo with a Nana-led costume (v0.4.1) | 28a9025a | 1 | 38420 |",
]
HEADER = "| path id | variant | feature ledger row | build | count | first seen |"


class HardwareEvidence(unittest.TestCase):
    def setUp(self):
        self.root = pathlib.Path(self.enterContext(tempfile.TemporaryDirectory()))

    def log(self, name, records):
        path = self.root / name
        path.write_bytes(b"".join(records))
        return path

    def run_tool(self, *args):
        return subprocess.run(
            [sys.executable, "-I", TOOL, *args],
            capture_output=True,
            text=True,
            encoding="utf-8",
            timeout=10,
        )

    def assert_report(self, result, rows, summary, builds):
        lines = result.stdout.splitlines()
        table = [line for line in lines if line.startswith("|")]
        self.assertGreaterEqual(len(table), 2, result.stdout)
        self.assertEqual(table[0], HEADER)
        self.assertRegex(table[1], r"^\|(?:\s*:?-{3,}:?\s*\|){6}$")
        self.assertEqual(table[2:], rows)
        self.assertEqual(lines[-2:], [summary, f"Builds seen: {builds}"])

    def assert_malformed(self, malformed):
        # Put a regular event and a complete record in the same file to
        # check that line numbers count ordinary input as well.
        path = self.log("events.log", [b"install result=installed\n", GOLDEN[0], *malformed])
        result = self.run_tool(path)
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertEqual(
            result.stderr.splitlines(),
            [
                f"{path}:{number}: malformed hardware evidence"
                for number in range(3, 3 + len(malformed))
            ],
        )
        self.assert_report(
            result, GOLDEN_ROWS[:1],
            f"Files read 1, records 1, groups 1, malformed {len(malformed)}, unmapped 0.",
            "28a9025a",
        )

    def test_literal_renderer_output(self):
        result = self.run_tool(self.log("events.log", GOLDEN))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stderr, "")
        self.assert_report(
            result, GOLDEN_ROWS, "Files read 1, records 4, groups 4, malformed 0, unmapped 0.", "28a9025a",
        )

    def test_moving_targets_map_to_preview_and_red_scoring(self):
        rows = [
            b"38420 hw=1 path=btt.path_preview build=28a9025a\n",
            b"38420 hw=1 path=btt.path_break build=28a9025a rule=any\n",
            b"38420 hw=1 path=btt.path_break build=28a9025a rule=selected\n",
        ]
        result = self.run_tool(self.log("events.log", rows))
        self.assertEqual(result.returncode, 0)
        self.assert_report(result, [
            "| btt.path_preview |  | Moving-target course preview (v0.5.0) | 28a9025a | 1 | 38420 |",
            "| btt.path_break | rule=any | Moving red target scoring (v0.5.0) | 28a9025a | 1 | 38420 |",
            "| btt.path_break | rule=selected | Moving red target scoring (v0.5.0) | 28a9025a | 1 | 38420 |",
        ], "Files read 1, records 3, groups 3, malformed 0, unmapped 0.", "28a9025a")
        self.assert_malformed([rows[0][:-1] + b" rule=any\n", rows[1].replace(b" rule=any", b""), rows[2].replace(b"selected", b"purple")])

    def test_ignores_ordinary_lines_without_the_marker_token(self):
        path = self.log("events.log", [
            b"install result=installed\n",
            b"\n",
            b"settings option=frame_meter path=form.palette\n",
            b"settings raw_hw=1 hw=10 hw=0\n",
            b"settings saved tag=caf\xc3\xa9",
        ])
        result = self.run_tool(path)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stderr, "")
        self.assert_report(
            result, [], "Files read 1, records 0, groups 0, malformed 0, unmapped 0.", "none",
        )

    def test_rotated_files_preserve_first_seen_and_separate_builds(self):
        previous = self.log("events.previous.log", [GOLDEN[0], GOLDEN[2]])
        other_build = GOLDEN[0].replace(b"28a9025a", b"017efefe-dirty")
        lower_uptime = GOLDEN[0].replace(b"38420 ", b"10 ")
        current = self.log("events.log", [other_build, lower_uptime, GOLDEN[0]])
        result = self.run_tool(previous, current)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stderr, "")
        self.assert_report(
            result,
            [
                "| form.palette | role=cpu kind=08 costume=06 from=03 | #113 | 28a9025a | 3 | 38420 |",
                GOLDEN_ROWS[2],
                "| form.palette | role=cpu kind=08 costume=06 from=03 | #113 | 017efefe-dirty | 1 | 38420 |",
            ],
            "Files read 2, records 5, groups 3, malformed 0, unmapped 0.",
            "28a9025a, 017efefe-dirty",
        )

    def test_accepts_boundaries_for_uptime_build_and_record_length(self):
        longest_build = b"abcdef0123456789abcdef0123456789abcdef01-dirty"
        longest_record = (
            b"123456789012345 hw=1 path=form.palette build=" + longest_build
            + b" role=cpu kind=ff costume=07 from=00\n"
        )
        self.assertEqual(len(longest_record), 128)
        maximum_uptime = b"18446744073709551615 hw=1 path=ic.refresh build=unknown role=p1 costume=04 target=solo\n"
        zero_uptime = b"0 hw=1 path=ic.refresh build=unknown role=cpu costume=07 target=pair\n"
        path = self.log("events.log", [longest_record, maximum_uptime, zero_uptime])
        result = self.run_tool(path)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stderr, "")
        build = longest_build.decode("ascii")
        self.assert_report(
            result,
            [
                f"| form.palette | role=cpu kind=ff costume=07 from=00 | #113 | {build} | 1 | 123456789012345 |",
                "| ic.refresh | role=p1 costume=04 target=solo | Solo with a Nana-led costume (v0.4.1) "
                "| unknown | 1 | 18446744073709551615 |",
                "| ic.refresh | role=cpu costume=07 target=pair | Solo with a Nana-led costume (v0.4.1) | unknown | 1 | 0 |",
            ],
            "Files read 1, records 3, groups 3, malformed 0, unmapped 0.",
            f"{build}, unknown",
        )

    def test_malformed_framing_uptime_and_build(self):
        record = GOLDEN[0]
        oversized = (
            b"1234567890123456 hw=1 path=form.palette build="
            b"abcdef0123456789abcdef0123456789abcdef01-dirty role=cpu kind=ff costume=07 from=00\n"
        )
        self.assertEqual(len(oversized), 129)
        self.assert_malformed([
            b"hw=1\n",
            b" " + record,
            record.replace(b"\n", b" \n"),
            record.replace(b" hw=1 ", b"  hw=1 "),
            record.replace(b" hw=1 ", b"\thw=1 "),
            record.replace(b"\n", b"\r\n"),
            record.replace(b"role=cpu", b"role=cp\xc3\xbc"),
            record.replace(b"38420", b"\xd9\xa3\xd9\xa8"),
            record.replace(b"38420", b"+38420"),
            record.replace(b"38420", b"-1"),
            record.replace(b"38420", b"3.8420"),
            record.replace(b"38420", b"18446744073709551616"),
            record.replace(b"38420 ", b""),
            record.replace(b"hw=1 path=form.palette", b"path=form.palette hw=1"),
            record.replace(b"path=form.palette build=28a9025a", b"build=28a9025a path=form.palette"),
            record.replace(b"path=form.palette", b"path="),
            record.replace(b"path=form.palette ", b""),
            record.replace(b"build=28a9025a ", b""),
            record.replace(b"28a9025a", b""),
            record.replace(b"28a9025a", b"28a9025"),
            record.replace(b"28a9025a", b"a" * 41),
            record.replace(b"28a9025a", b"28A9025A"),
            record.replace(b"28a9025a", b"28a9025g"),
            record.replace(b"28a9025a", b"28a9025a-DIRTY"),
            record.replace(b"28a9025a", b"unknown-dirty"),
            oversized,
            record.removesuffix(b"\n"),
        ])

    def test_malformed_form_palette_fields(self):
        record = GOLDEN[0]
        self.assert_malformed([
            b"38420 hw=1 path=form.palette build=28a9025a\n",
            record.replace(b"role=cpu ", b""),
            record.replace(b"role=cpu", b"role=p2"),
            record.replace(b"kind=08 ", b""),
            record.replace(b"kind=08", b"kind=0"),
            record.replace(b"kind=08", b"kind=008"),
            record.replace(b"kind=08", b"kind=4B"),
            record.replace(b"kind=08", b"kind=zz"),
            record.replace(b"costume=06 ", b""),
            record.replace(b"costume=06", b"costume=08"),
            record.replace(b" from=03", b""),
            record.replace(b"from=03", b"from=08"),
            record.replace(b"costume=06 from=03", b"from=03 costume=06"),
            record.replace(b"kind=08", b"kind=08 kind=08"),
            record.replace(b"\n", b" target=solo\n"),
        ])

    def test_malformed_ice_climbers_fields(self):
        record = GOLDEN[2]
        self.assert_malformed([
            b"38420 hw=1 path=ic.refresh build=28a9025a\n",
            record.replace(b"role=cpu ", b""),
            record.replace(b"role=cpu", b"role=p2"),
            record.replace(b"costume=07 ", b""),
            record.replace(b"costume=07", b"costume=03"),
            record.replace(b"costume=07", b"costume=08"),
            record.replace(b"costume=07", b"costume=7"),
            record.replace(b" target=pair", b""),
            record.replace(b"target=pair", b"target=single"),
            record.replace(b"target=pair", b"target=PAIR"),
            record.replace(b"costume=07 target=pair", b"target=pair costume=07"),
            record.replace(b"costume=07", b"kind=4b costume=07"),
            record.replace(b"\n", b" from=03\n"),
        ])

    def test_unmapped_paths_preserve_variant_order_and_count_records(self):
        original = b"80 hw=1 path=future_2.tag_3 build=28a9025a seat=CPU-1 value_id=.A_2\n"
        another_order = b"90 hw=1 path=future_2.tag_3 build=28a9025a value_id=.A_2 seat=CPU-1\n"
        repeat = original.replace(b"80 ", b"120 ", 1)
        no_fields = b"100 hw=1 path=future_2.tag_3 build=28a9025a\n"
        result = self.run_tool(self.log("events.log", [original, another_order, no_fields, repeat]))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stderr, "")
        self.assert_report(
            result,
            [
                "| future_2.tag_3 | seat=CPU-1 value_id=.A_2 | unmapped | 28a9025a | 2 | 80 |",
                "| future_2.tag_3 | value_id=.A_2 seat=CPU-1 | unmapped | 28a9025a | 1 | 90 |",
                "| future_2.tag_3 |  | unmapped | 28a9025a | 1 | 100 |",
            ],
            "Files read 1, records 4, groups 3, malformed 0, unmapped 4.",
            "28a9025a",
        )

    def test_malformed_unmapped_path_and_fields(self):
        prefix = b"80 hw=1 path=future_2.tag_3 build=28a9025a"
        record = prefix + b" seat=CPU-1\n"
        self.assert_malformed([
            record.replace(b"future_2.tag_3", b".future"),
            record.replace(b"future_2.tag_3", b"future."),
            record.replace(b"future_2.tag_3", b"future..example"),
            record.replace(b"future_2.tag_3", b"Future.example"),
            record.replace(b"future_2.tag_3", b"future-example"),
            prefix + b" \n",
            prefix + b" seat\n",
            prefix + b" seat=\n",
            prefix + b" =CPU-1\n",
            prefix + b" seat2=CPU-1\n",
            prefix + b" Seat=CPU-1\n",
            prefix + b" seat=CPU|1\n",
            prefix + b" seat=CPU=1\n",
            prefix + b" seat=CPU-1 seat=CPU-2\n",
            prefix + b" seat=CPU-1  target=pair\n",
        ])

    def test_read_error_names_the_file_and_keeps_other_files(self):
        missing = self.root / "events.previous.log"
        path = self.log("events.log", [GOLDEN[0]])
        result = self.run_tool(missing, path)
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertTrue(result.stderr.startswith(f"{missing}:"), result.stderr)
        self.assert_report(
            result, GOLDEN_ROWS[:1], "Files read 1, records 1, groups 1, malformed 0, unmapped 0.", "28a9025a",
        )

    def test_help_explains_the_evidence_and_its_source(self):
        result = self.run_tool("--help")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stderr, "")
        help_text = result.stdout.lower()
        for term in ("build", "crash", "eden", "picture", "sound", "console"):
            with self.subTest(term=term):
                self.assertIn(term, help_text)


if __name__ == "__main__":
    unittest.main()
