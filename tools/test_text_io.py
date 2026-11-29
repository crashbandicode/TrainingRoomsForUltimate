"""Host test: every tool here names UTF-8 for the text it reads and writes, and the line ending of the text it writes.

Python takes both from the system when a call does not name them. On Windows that is the ANSI code page and CRLF:
a ledger with a prime sign could not be written (cp1252), a generated table differed from the committed one in its
first line (CRLF), and rustfmt refused a source file from a text pipe (the Ally, 2026-11-28 and 2026-11-29). The
checks read each script's syntax tree, so they fail on every host:

- text file reads and writes name UTF-8;
- text file writes use LF or no newline translation (not the OS default);
- a `subprocess` call with `text=True` or `universal_newlines=True` names `encoding='utf-8'`.

A mode that is not a string literal cannot be read here and is reported.
"""
import ast
import pathlib
import re
import unittest

TOOLS = pathlib.Path(__file__).resolve().parent
MODE = re.compile(r'[rwaxbt+]+\Z')
UTF8 = ('utf-8', 'utf8')


def constant(node):
    return node.value if isinstance(node, ast.Constant) else None


def names_utf8(node):
    return isinstance(constant(node), str) and constant(node).lower() in UTF8


def preserves_lf(keywords):
    return constant(keywords.get('newline')) in ('', '\n')


def problems(text):
    """[(line, what is missing)] of one script."""
    found = []
    for node in ast.walk(ast.parse(text)):
        if not isinstance(node, ast.Call):
            continue
        keywords = {k.arg: k.value for k in node.keywords if k.arg}
        func = node.func
        name = func.id if isinstance(func, ast.Name) else func.attr if isinstance(func, ast.Attribute) else None
        missing = []
        if name == 'open':
            builtin = isinstance(func, ast.Name)
            # open(file, mode) and <path>.open(mode); tarfile.open(name, 'r:gz') or Image.open(file) are not text files.
            position = 1 if builtin else 0
            mode_node = keywords.get('mode', node.args[position] if len(node.args) > position else None)
            if not builtin and mode_node is None and node.args:
                continue
            mode = 'r' if mode_node is None else constant(mode_node)
            if not isinstance(mode, str):
                if builtin:
                    missing.append('a literal mode')
                else:
                    continue
            elif not MODE.match(mode):
                continue
            elif 'b' not in mode:
                if not names_utf8(keywords.get('encoding')):
                    missing.append("encoding='utf-8'")
                if set(mode) & set('wax+') and not preserves_lf(keywords):
                    missing.append("newline='' or '\\n'")
        elif name == 'read_text' and isinstance(func, ast.Attribute):
            if not names_utf8(keywords.get('encoding', node.args[0] if node.args else None)):
                missing.append("encoding='utf-8'")
        elif name == 'write_text' and isinstance(func, ast.Attribute):
            if not names_utf8(keywords.get('encoding', node.args[1] if len(node.args) > 1 else None)):
                missing.append("encoding='utf-8'")
            if not preserves_lf(keywords):
                missing.append("newline='' or '\\n'")
        elif isinstance(func, ast.Attribute) and isinstance(func.value, ast.Name) and func.value.id == 'subprocess':
            if any(constant(keywords.get(k)) is True for k in ('text', 'universal_newlines')) \
                    and not names_utf8(keywords.get('encoding')):
                missing.append("encoding='utf-8'")
        if missing:
            found.append((node.lineno, ', '.join(missing)))
    return sorted(found)


class Rules(unittest.TestCase):
    def test_default_or_crlf_translation_is_not_a_portable_write(self):
        for writer in ("open(p, 'w'", "p.open('w'", "p.write_text(s"):
            for ending in ("None", repr("\r\n")):
                with self.subTest(writer=writer, ending=ending):
                    self.assertTrue(problems(f"{writer}, encoding='utf-8', newline={ending})"))

    def test_the_checks_see_each_kind_of_call(self):
        bad = '''
open(p)
open(p, 'w', encoding='utf-8')
open(p, mode)
path.open('a', encoding='utf-8')
path.read_text()
path.write_text(s, encoding='utf-8')
subprocess.run(c, text=True)
subprocess.check_output(c, universal_newlines=True)
'''
        self.assertEqual(problems(bad), [
            (2, "encoding='utf-8'"), (3, "newline='' or '\\n'"), (4, 'a literal mode'), (5, "newline='' or '\\n'"),
            (6, "encoding='utf-8'"), (7, "newline='' or '\\n'"), (8, "encoding='utf-8'"), (9, "encoding='utf-8'")])

    def test_the_checks_pass_the_named_and_the_binary_calls(self):
        good = '''
open(p, encoding='utf-8')
open(p, 'rb').read()
open(p, 'wb').write(b)
open(p, 'w', encoding='utf-8', newline='\\n')
open(p, 'a', encoding='UTF-8', newline='')
path.open('rb')
path.read_text('utf-8', 'replace')
path.read_text(encoding='utf-8')
path.write_text(s, 'utf-8', newline='\\n')
path.read_bytes()
tarfile.open(name, 'r:gz')
Image.open(file)
subprocess.run(c, capture_output=True)
subprocess.run(c, text=True, encoding='utf-8')
'''
        self.assertEqual(problems(good), [])


class Tools(unittest.TestCase):
    def test_every_text_file_and_pipe_names_utf8_and_its_line_ending(self):
        bare = []
        for path in sorted(TOOLS.glob('*.py')):
            bare += [f'{path.name}:{line}: {what}' for line, what in problems(path.read_text('utf-8'))]
        self.assertFalse(bare, f'{len(bare)} call(s) leave the encoding or the line ending to the system:\n' + '\n'.join(bare))


if __name__ == '__main__':
    unittest.main()
