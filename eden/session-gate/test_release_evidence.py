"""Release packet pin and route tests. No guest or pad is needed."""
import json
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import materialize
import release_evidence


class ReleaseBindings(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.module = self.root / "native_adapter.py"
        self.module.write_text("def read(ctx): return 'qualified'\n")
        self.artifact = {"profile": "release", "commit": "a" * 40, "nro_sha256": "b" * 64,
                         "elf_sha256": "c" * 64}
        self.files = {self.module.name: release_evidence.digest(self.module)}
        self.routes = {route: ["native_adapter", "read"] for route in release_evidence.TRAINING_ROUTES}
        self.spec = self.root / release_evidence.PIN

    def write(self):
        self.spec.write_text(json.dumps({"schema": 1, "artifact": self.artifact, "files": self.files,
                                         "routes": self.routes}))
        return release_evidence.digest(self.spec)

    def test_exact_candidate_and_every_required_route(self):
        result = release_evidence.read_spec(self.spec, pin=self.write(), artifact=self.artifact,
                                            required=release_evidence.TRAINING_ROUTES)
        self.assertEqual(set(result["routes"]), release_evidence.TRAINING_ROUTES)
        self.routes.pop("external_load")
        with self.assertRaisesRegex(ValueError, "required direct observation routes"):
            release_evidence.read_spec(self.spec, pin=self.write(), artifact=self.artifact,
                                       required=release_evidence.TRAINING_ROUTES)

    def test_rejects_other_artifacts_and_changed_spec_or_adapter(self):
        pin = self.write()
        for artifact in ({**self.artifact, "profile": "diag"}, {**self.artifact, "elf_sha256": "0" * 64}):
            with self.assertRaisesRegex(ValueError, "exact release"):
                release_evidence.read_spec(self.spec, pin=pin, artifact=artifact, required=set())
        with self.assertRaisesRegex(ValueError, "recorded SHA-256"):
            release_evidence.read_spec(self.spec, pin="f" * 64, artifact=self.artifact, required=set())
        self.module.write_text("def read(ctx): return 'changed'\n")
        with self.assertRaisesRegex(ValueError, "invalid direct observation file"):
            release_evidence.read_spec(self.spec, pin=pin, artifact=self.artifact, required=set())

    def test_rejects_route_file_collisions_and_path_traversal(self):
        for path in ("../native_adapter.py", "steps.py", "release_steps.py"):
            self.files[path] = "0" * 64
            with self.assertRaisesRegex(ValueError, "invalid direct observation file"):
                release_evidence.read_spec(self.spec, pin=self.write(), artifact=self.artifact, required=set())
            del self.files[path]

    def test_runtime_runs_only_pinned_adapter(self):
        plugin = {**self.artifact, "evidence_sha256": self.write()}
        ctx = SimpleNamespace(runner=SimpleNamespace(plan={"target": {"plugin": plugin}}))
        with patch.object(release_evidence, "HERE", self.root), patch.object(sys, "path", sys.path.copy()):
            try:
                self.assertEqual(release_evidence.run(ctx, "recording_reset"), "qualified")
                self.module.write_text("def read(ctx): return 'changed'\n")
                with self.assertRaisesRegex(RuntimeError, "binding failed"):
                    release_evidence.run(ctx, "recording_reset")
            finally:
                sys.modules.pop("native_adapter", None)

    def test_every_live_row_uses_release_entrypoints(self):
        for waiting in (False, True):
            routes = materialize.plan_rows(waiting)
            self.assertTrue(all(step["run"].startswith("release_steps.py:")
                                for row in routes for step in row["steps"]))
        ids = {row["id"] for row in materialize.plan_rows(False)}
        self.assertTrue({"external-load-during-take", "ice-climbers-live-loss", "cpu-lockout"} <= ids)


if __name__ == "__main__":
    unittest.main()
