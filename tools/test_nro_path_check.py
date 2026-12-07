"""Seed build-machine paths into mock NROs and check the command's verdict."""
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest


CHECKER = Path(__file__).with_name("nro_path_check.py")


def nro(rodata):
    header = bytearray(0x80)
    header[0x10:0x14] = b"NRO0"
    struct.pack_into("<II", header, 0x28, len(header), len(rodata))
    return header + rodata


class NroPathCheck(unittest.TestCase):
    def run_check(self, *nros):
        with tempfile.TemporaryDirectory() as directory:
            paths = []
            for index, nro in enumerate(nros):
                path = Path(directory, f"file-{index}.nro")
                path.write_bytes(nro)
                paths.append(path)
            return subprocess.run(
                [sys.executable, "-I", CHECKER, *paths],
                capture_output=True, encoding="utf-8", check=False,
            )

    def test_build_machine_paths_fail(self):
        for path in (
            b"packed.rs/home/builder/rust/lib.rs",
            rb"packed.rsC:\Users\builder\.cargo\registry\src\foo-2\src\lib.rs",
            b"/mnt/build user/source/library.rs",
            rb"R:\build user\source\library.rs",
            rb"\\ci\checkout\source\library.rs",
        ):
            with self.subTest(path=path):
                result = self.run_check(nro(path))
                self.assertEqual(result.returncode, 1)
                self.assertIn("build-machine path at 0x", result.stderr)

    def test_relative_and_virtual_paths_pass(self):
        result = self.run_check(
            nro(
                b"\0src/model/mod.rs\0foo-1.0.0/src/lib.rs\0"
                + rb"src\model\mod.rs" + b"\0/rustc/" + b"a" * 40
                + b"/library/core/src/lib.rs\0/rustc/" + b"a" * 40
                + rb"\library\core\src\lib.rs" + b"\0/cargo/build-dir/release/out/table.rs\0"
                + rb"/cargo/build-dir\release\out\table.rs" + b"\0"
                + b"sd:/ultimate/TrainingRooms/events.log"
            ),
            nro(b"\0src/engine/../model/ui.rs"),
        )
        self.assertEqual(result.returncode, 0)
        self.assertEqual(result.stdout.count("PASS"), 2)

    def test_one_bad_input_fails_the_combined_check(self):
        result = self.run_check(b"not an NRO", nro(b"src/model/frame.rs"))
        self.assertEqual(result.returncode, 1)
        self.assertIn("FAIL file-0.nro: expected an NRO0 file", result.stderr)
        self.assertIn("PASS file-1.nro: no build-machine path", result.stdout)

    def test_an_empty_scan_fails(self):
        for data in (
            b"\0" * 0x10 + b"NRO0",
            nro(b""),
            nro(b"no Rust source locations"),
            nro(b"no source here") + b"src/model/frame.rs",
            nro(b"src/model/frame.rs")[:-1],
        ):
            with self.subTest(data=data):
                result = self.run_check(data)
                self.assertEqual(result.returncode, 1, result.stdout)
                self.assertIn("FAIL file-0.nro", result.stderr)

    def test_missing_input_fails(self):
        with tempfile.TemporaryDirectory() as directory:
            result = subprocess.run(
                [sys.executable, "-I", CHECKER, Path(directory, "missing.nro")],
                capture_output=True, encoding="utf-8", check=False,
            )
        self.assertEqual(result.returncode, 1)
        self.assertIn("FAIL missing.nro:", result.stderr)


if __name__ == "__main__":
    unittest.main()
