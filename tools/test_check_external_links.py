"""Host tests of tools/check_external_links.py against a server on 127.0.0.1 (no outside network).

Run by `tests/docs_gates.rs` (`python3 -I tools/test_check_external_links.py`). The local server answers a fixed set of
paths: 200, 404, a redirect, HEAD refused with 405 (GET fine), HEAD with an error but GET fine, and a slow one.
"""
import contextlib
import http.server
import io
import json
import pathlib
import re
import shutil
import sys
import tempfile
import threading
import time
import unittest
import urllib.error
from unittest import mock

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))  # python3 -I leaves the script's folder out
import check_external_links as c  # noqa: E402
import test_docs_check as fixtures  # noqa: E402


class Handler(http.server.BaseHTTPRequestHandler):
    hits = []

    def log_message(self, *args):
        pass

    def respond(self, code, body=b"ok", headers=()):
        self.send_response(code)
        for name, value in headers:
            self.send_header(name, value)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)

    def handle_any(self):
        try:
            self.answer()
        except (BrokenPipeError, ConnectionResetError):
            pass  # the client gave up (the timeout test)

    def answer(self):
        Handler.hits.append((self.command, self.path))
        path = self.path.split("#")[0]
        if path == "/ok":
            self.respond(200)
        elif path == "/gone":
            self.respond(404)
        elif path == "/moved":
            self.respond(301, headers=[("Location", "/ok")])
        elif path == "/no-head":
            self.respond(405 if self.command == "HEAD" else 200)
        elif path == "/head-error":
            self.respond(500 if self.command == "HEAD" else 200)
        elif path == "/slow":
            time.sleep(1)
            self.respond(200)
        elif path == "/api":
            self.respond(200, json.dumps(Handler.api).encode(), [("Content-Type", "application/json")])
        elif path == "/invalid-json":
            self.respond(200, b"invalid", [("Content-Type", "application/json")])
        else:
            self.respond(404)

    do_GET = do_HEAD = handle_any
    api = []


class Server:
    def __enter__(self):
        Handler.hits = []
        self.httpd = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.base = f"http://127.0.0.1:{self.httpd.server_address[1]}"
        threading.Thread(target=self.httpd.serve_forever, kwargs={"poll_interval": 0.02}, daemon=True).start()
        return self

    def __exit__(self, *exc):
        self.httpd.shutdown()
        self.httpd.server_close()


def build(files):
    root = fixtures.build(files)
    unittest.addModuleCleanup(shutil.rmtree, root)
    return root


def tree(base, *paths, readme=None):
    links = "\n".join(f"[l{i}]({base}{p})" for i, p in enumerate(paths))
    readme = fixtures.CLEAN["README.md"] if readme is None else readme
    return build({**fixtures.CLEAN, "README.md": readme + "\n" + links + "\n"})


def report(root, *, skip_forge_links=True, **options):
    out = io.StringIO()
    if skip_forge_links:
        options["skip"] = ("^" + re.escape(c.docs_check.RELEASE_URL), *options.get("skip", ()))
    code = c.run(root, out=out, **options)
    return code, out.getvalue()


class Statuses(unittest.TestCase):
    def test_200_is_ok_and_the_exit_is_0(self):
        with Server() as s:
            code, text = report(tree(s.base, "/ok"), api=None)
        self.assertEqual(code, 0, text)
        self.assertIn("OK", text)
        self.assertIn("1 ok, 0 moved, 0 failed", text)

    def test_404_fails_with_the_page_that_uses_it(self):
        with Server() as s:
            code, text = report(tree(s.base, "/ok", "/gone"), api=None)
        self.assertEqual(code, 1, text)
        self.assertIn(f"FAIL   404 {s.base}/gone", text)
        self.assertIn("README.md:", text)
        self.assertIn("1 ok, 0 moved, 1 failed", text)

    def test_a_redirect_is_a_warning_and_fails_only_with_strict(self):
        with Server() as s:
            root = tree(s.base, "/moved")
            code, text = report(root, api=None)
            strict, _ = report(root, api=None, strict=True)
        self.assertEqual(code, 0, text)
        self.assertIn(f"MOVED", text)
        self.assertIn(f"-> {s.base}/ok", text)
        self.assertEqual(strict, 1)

    def test_a_server_that_refuses_head_is_asked_again_with_get(self):
        with Server() as s:
            code, text = report(tree(s.base, "/no-head", "/head-error"), api=None)
        self.assertEqual(code, 0, text)
        self.assertEqual(sorted(m for m, p in Handler.hits if p == "/no-head"), ["GET", "HEAD"])

    def test_a_link_that_is_not_answered_in_time_fails(self):
        with Server() as s:
            code, text = report(tree(s.base, "/slow"), api=None, timeout=0.3)
        self.assertEqual(code, 1, text)
        self.assertIn("FAIL", text)

    def test_a_refused_connection_fails(self):
        code, text = report(tree("http://127.0.0.1:9", "/x"), api=None, timeout=2)
        self.assertEqual(code, 1, text)

    def test_one_url_is_asked_once_however_often_it_is_used(self):
        with Server() as s:
            code, text = report(tree(s.base, "/ok", "/ok#a", "/ok#b"), api=None)
        self.assertEqual(code, 0, text)
        self.assertEqual(len([h for h in Handler.hits if h[0] == "HEAD" and h[1] == "/ok"]), 1)
        self.assertIn("1 URLs", text)

    def test_skip_leaves_a_url_alone(self):
        with Server() as s:
            code, text = report(tree(s.base, "/gone"), api=None, skip=["/gone$"])
        self.assertEqual(code, 0, text)
        self.assertEqual(Handler.hits, [])

    def test_nothing_is_changed(self):
        with Server() as s:
            root = tree(s.base, "/gone")
            before = (pathlib.Path(root) / "README.md").read_text(encoding="utf-8")
            report(root, api=None)
        self.assertEqual((pathlib.Path(root) / "README.md").read_text(encoding="utf-8"), before)


class StaleRelease(unittest.TestCase):
    def test_newer_published_stable_releases_are_reported_in_version_order(self):
        Handler.api = [
            {"tag_name": "v0.4.10", "draft": False, "prerelease": False},
            {"tag_name": "v0.4.0", "draft": False, "prerelease": False},
            {"tag_name": "v0.4.2", "draft": False, "prerelease": False},
            {"tag_name": "v0.4.2", "draft": False, "prerelease": False},
            {"tag_name": "v0.5.0", "draft": True, "prerelease": False},
            {"tag_name": "v0.4.1", "draft": False, "prerelease": True},
        ]
        with Server() as s:
            code, text = report(tree(s.base, "/ok"), api=f"{s.base}/api")
        self.assertEqual(code, 1, text)
        self.assertEqual([line for line in text.splitlines() if line.startswith("STALE")], [
            "STALE  README.md names stable release v0.4.0. The forge has published v0.4.2.",
            "STALE  README.md names stable release v0.4.0. The forge has published v0.4.10.",
        ])
        self.assertIn("2 stale (stable release v0.4.0)", text)

    def test_candidates_numeric_prereleases_and_drafts_leave_stable_current(self):
        Handler.api = [
            {"tag_name": "v0.4.0", "draft": False, "prerelease": False},
            {"tag_name": "v0.3.9", "draft": False, "prerelease": False},
            {"tag_name": "v0.4.1", "draft": False, "prerelease": True},
            {"tag_name": "v0.4.2-rc.1", "draft": False, "prerelease": False},
            {"tag_name": "v0.4.3-alpha", "draft": False, "prerelease": False},
            {"tag_name": "v0.5.0", "draft": True, "prerelease": False},
            {"tag_name": "nightly", "draft": False, "prerelease": False},
        ]
        with Server() as s:
            code, text = report(tree(s.base, "/ok"), api=f"{s.base}/api")
        self.assertEqual(code, 0, text)
        self.assertIn("0 stale (stable release v0.4.0)", text)

    def test_an_optional_readme_prerelease_keeps_the_stable_comparison(self):
        Handler.api = [
            {"tag_name": "v0.4.1", "draft": False, "prerelease": True},
            {"tag_name": "v0.4.0", "draft": False, "prerelease": False},
        ]
        readme = fixtures.CLEAN["README.md"].replace(fixtures.STABLE, f"{fixtures.STABLE} · {fixtures.PRE_RELEASE}")
        with Server() as s:
            code, text = report(tree(s.base, "/ok", readme=readme), api=f"{s.base}/api")
        self.assertEqual(code, 0, text)
        self.assertIn("0 stale (stable release v0.4.0)", text)

    def test_an_unreadable_release_list_fails(self):
        with Server() as s:
            for path in ("/nothing-here", "/invalid-json"):
                with self.subTest(path=path):
                    code, text = report(tree(s.base, "/ok"), api=f"{s.base}{path}")
                    self.assertEqual(code, 1, text)
                    self.assertIn("the release list could not be read", text)

    def test_an_invalid_release_list_fails(self):
        for payload in (
            {"message": "invalid"},
            ["v0.4.1"],
            [{}],
            [{"tag_name": 1}],
            [{"tag_name": "v0.4.1", "draft": "false"}],
            [{"tag_name": "v0.4.1", "prerelease": "false"}],
        ):
            Handler.api = payload
            with self.subTest(payload=payload), Server() as s:
                code, text = report(tree(s.base, "/ok"), api=f"{s.base}/api")
                self.assertEqual(code, 1, text)
                self.assertIn("the release list could not be read", text)

    def test_stable_release_tags_must_match_the_readme_version_syntax(self):
        tags = ["v0.4.1", "v00.5.0", "v0.5.0+local", "v0.5.0\n", "0.5.0", "v0.5", "v0.3.9"]
        self.assertEqual(c.newer_releases(tags, "v0.4.0"), ["v0.4.1"])

    def test_the_named_stable_release_link_is_checked(self):
        root = tree("http://127.0.0.1:9")
        url = c.docs_check.RELEASE_URL + "v0.4.0"
        missing = urllib.error.HTTPError(url, 404, "missing", None, None)
        with mock.patch.object(c, "ask", side_effect=missing) as ask:
            code, text = report(root, api=None, skip_forge_links=False)
        self.assertEqual(code, 1, text)
        self.assertIn(f"FAIL   404 {url}", text)
        self.assertEqual(ask.call_args_list, [mock.call(url, "HEAD", 15), mock.call(url, "GET", 15)])


class Options(unittest.TestCase):
    def test_a_missing_stable_release_line_is_a_usage_error(self):
        root = build({"README.md": "# x\n", "docs/README.md": "# d\n"})
        code, text = report(root, api=None)
        self.assertEqual(code, 2, text)
        self.assertIn("README.md:1", text)
        self.assertIn("Stable release declaration", text)

    def test_a_wrong_stable_release_link_is_a_usage_error(self):
        readme = fixtures.CLEAN["README.md"].replace(c.docs_check.RELEASE_URL + "v0.4.0",
                                                    c.docs_check.RELEASE_URL + "v0.4.1")
        root = tree("http://127.0.0.1:9", "/gone", readme=readme)
        with mock.patch.object(c, "ask") as ask:
            code, text = report(root, api=None)
        self.assertEqual(code, 2, text)
        self.assertIn("direct Forgejo release link", text)
        ask.assert_not_called()

    def test_main_exits_2_without_a_docs_folder(self):
        with tempfile.TemporaryDirectory() as root, contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(c.main(["--root", root]), 2)


if __name__ == "__main__":
    unittest.main()
