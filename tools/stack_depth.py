#!/usr/bin/python3
"""Static stack analysis of the plugin's ELF (the `.so` cargo-skyline turns into the NRO), stream/stack 2026-11-02.

Per function: the bytes its prologue moves SP down by (the straight-line prologue simulated, including LLVM's inline
stack-probe loop `sub x9, sp, #…; … mov sp, x9`, and the parts of it the machine outliner moved into an
`OUTLINED_FUNCTION_*`, which opt-level "z" runs: rc.8 R6). Call graph: direct `bl`, and tail `b` to a function start.
Per entry: the deepest path, frames summed. Indirect calls (`blr`, vtables, `fmt` trait objects) and imports (SDK) are not followed, so
every number is a lower bound; the measured high-water marks of the diag build cover the rest (`model::thread_stacks`).

    python3 -I tools/stack_depth.py <elf> frames [--min N]       functions with frames of at least N bytes (default 4096)
    python3 -I tools/stack_depth.py <elf> entry <regex> [--path]  deepest path from each matching function
    python3 -I tools/stack_depth.py <elf> table [<thread_stacks.rs>]
        each row of model::thread_stacks against the ELF: thread_start's own frame plus the deepest path of the row's
        spawn shim; exit 1 when a row's static_bound is below that or its stack is below the required size.

The ELF is `<target>/aarch64-skyline-switch/release/libtraining_rooms.so` of a diag build.
"""
import re
import subprocess
import sys

OBJDUMP = "/usr/bin/llvm-objdump-21"

FUNC_RE = re.compile(r"^([0-9a-f]+) <(.+)>:$")
INSN_RE = re.compile(r"^\s*([0-9a-f]+):\s+(\S+)\s*(.*)$")
IMM_RE = re.compile(r"#(-?0x[0-9a-f]+|-?\d+)")
SDK_RESERVE = 16 * 1024


def imm(text):
    m = IMM_RE.search(text)
    if not m:
        return None
    v = int(m.group(1), 0)
    if "lsl #12" in text:
        v <<= 12
    return v


def parse(text):
    """objdump -d text -> {address: {"addr", "name", "insns": [(address, op, args)]}}."""
    funcs = {}
    cur = None
    for line in text.splitlines():
        m = FUNC_RE.match(line)
        if m:
            cur = {"addr": int(m.group(1), 16), "name": m.group(2), "insns": []}
            funcs[cur["addr"]] = cur
            continue
        if cur is None:
            continue
        m = INSN_RE.match(line)
        if m:
            cur["insns"].append((int(m.group(1), 16), m.group(2), m.group(3)))
    return funcs


OUTLINED = "OUTLINED_FUNCTION_"


def spliced(insns, funcs):
    """The prologue's instructions with each `bl`/`b` to an `OUTLINED_FUNCTION_*` replaced by that function's body (opt-level
    "z" runs LLVM's machine outliner, which moves register saves and `sub sp` out of prologues); stops at a tail `b`."""
    out = []
    for insn in insns[:96]:
        _, op, args = insn
        t = target(args) if op in ("bl", "b") else None
        if t is not None and funcs is not None and t in funcs and funcs[t]["name"].startswith(OUTLINED):
            out.extend(i for i in funcs[t]["insns"] if i[1] != "ret")
            if op == "b":
                break
            continue
        out.append(insn)
    return out


def frame_of(insns, funcs=None):
    """Bytes the prologue moves SP down by: the deepest point of the straight-line prologue."""
    sp = 0
    x9 = None
    deepest = 0
    for _, op, args in spliced(insns, funcs):
        a = args.replace(" ", "")
        if op == "sub" and a.startswith("sp,sp,#"):
            sp += imm(args) or 0
        elif op == "add" and a.startswith("sp,sp,#"):
            sp -= imm(args) or 0
        elif op in ("stp", "str") and "]!" in a and ",[sp,#-" in a:
            sp += -imm(args.split("[sp")[1])
        elif op == "sub" and a.startswith("x9,sp,#"):
            x9 = sp + (imm(args) or 0)
        elif op == "sub" and a.startswith("x9,x9,#") and x9 is not None:
            x9 += imm(args) or 0
        elif op == "mov" and a == "sp,x9" and x9 is not None:
            sp = x9
        elif op in ("bl", "blr", "ret", "br"):
            break
        deepest = max(deepest, sp)
    return max(deepest, sp)


def target(args):
    m = re.match(r"(?:0x)?([0-9a-f]+)\s*<(.+)>", args.strip())
    if not m:
        return None
    return int(m.group(1), 16)


def link(funcs):
    starts = set(funcs)
    for addr, f in funcs.items():
        if f["name"].startswith(OUTLINED):
            # Its `sub sp` belongs to the prologue that calls it (counted there); only its own LR save is its frame.
            f["frame"] = 16 if any(op == "str" and args.replace(" ", "").startswith("x30,[sp,#-") for _, op, args in f["insns"]) else 0
        else:
            f["frame"] = frame_of(f["insns"], funcs)
        calls, indirect = set(), 0
        for _, op, args in f["insns"]:
            if op in ("bl", "b"):
                t = target(args)
                if t in starts and t != addr and not funcs[t]["name"].endswith("@plt"):
                    calls.add(t)
            elif op == "blr":
                indirect += 1
        f["calls"], f["indirect"] = calls, indirect
    return funcs


def analyse(elf):
    out = subprocess.run([OBJDUMP, "-d", "--no-show-raw-insn", "--demangle", elf], capture_output=True, text=True, check=True, encoding="utf-8").stdout
    return link(parse(out))


def components(funcs):
    """Strongly connected component and local bit for each node (Kosaraju, O(V+E))."""
    seen, finished = set(), []
    for root in funcs:
        if root in seen:
            continue
        seen.add(root)
        stack = [(root, iter(funcs[root]["calls"]))]
        while stack:
            a, children = stack[-1]
            c = next(children, None)
            if c is None:
                finished.append(a)
                stack.pop()
            elif c not in seen:
                seen.add(c)
                stack.append((c, iter(funcs[c]["calls"])))
    reverse = {a: [] for a in funcs}
    for a, f in funcs.items():
        for c in f["calls"]:
            reverse[c].append(a)
    group, bit = {}, {}
    for root in reversed(finished):
        if root in group:
            continue
        group[root] = root
        stack, members = [root], []
        while stack:
            a = stack.pop()
            members.append(a)
            for c in reverse[a]:
                if c not in group:
                    group[c] = root
                    stack.append(c)
        for i, a in enumerate(members):
            bit[a] = 1 << i
    return group, bit


def deepest(funcs, root):
    """Longest simple direct-call path; still a LOWER bound on actual stack use.

    A repeated function ends that path, not all future visits to that node.
    Cache by node AND the already visited nodes in its strongly connected
    component. Once a path leaves a component it cannot return, so ancestors
    in other components cannot affect its suffix. This avoids context-dependent
    cycle cuts poisoning another caller's cached result. Sorting only chooses
    a reproducible witness when equally deep paths exist.

    DAGs take O(V+E) states. A cyclic component of m nodes can require O(m*2**m)
    states: this is an exact simple-path search, not an arbitrary cycle cap or
    a sum of mutually exclusive paths. Recursive repetitions, indirect calls
    and external frames remain outside this lower-bound contract.
    """
    group, bit = components(funcs)
    memo = {}
    children = {a: sorted(f["calls"], key=lambda c: (funcs[c]["name"], c)) for a, f in funcs.items()}
    sys.setrecursionlimit(100000)

    def go(a, visited):
        if visited & bit[a]:
            return 0, ()
        key = a, visited
        if key in memo:
            return memo[key]
        best, path = 0, ()
        following = visited | bit[a]
        for c in children[a]:
            d, p = go(c, following if group[c] == group[a] else 0)
            if d > best or (d == best and p and not path):
                best, path = d, p
        result = funcs[a]["frame"] + best, (a,) + path
        memo[key] = result
        return result

    depth, path = go(root, 0)
    return depth, list(path)


ROW_RE = re.compile(r'row\(ThreadId::(\w+),\s*c?"([^"]+)",\s*(\d+)\s*\*\s*KIB,\s*([\d_]+),\s*([\d_]+),\s*"[^"]*",\s*"([^"]+)"\s*\)(?:\.with_external\(([\d_]+)\))?')


def table_rows(text):
    return [(m.group(1), m.group(2), int(m.group(3)) * 1024, int(m.group(4).replace("_", "")), int(m.group(5).replace("_", "")), m.group(6), int((m.group(7) or "0").replace("_", "")))
            for m in ROW_RE.finditer(text)]


def required(static_bound, measured):
    need = max(static_bound, measured)
    total = need + need // 4 + SDK_RESERVE
    return -(-total // 4096) * 4096


def check_table(funcs, rows):
    """Lines of the report and the number of failures."""
    # Entries: `runtime::threads::imp::{detached,joined}::<closure>` (static stacks through nn::os, entered by the SDK's
    # thread start), or std's `spawn_unchecked` shims (std threads, entered from `thread_start`).
    entries = [f for f in funcs.values() if "threads::imp::detached::<" in f["name"] or "threads::imp::joined::<" in f["name"]]
    start = next((f for f in funcs.values() if f["name"].endswith("::thread_start")), None)
    base = 0 if entries else (start["frame"] if start else 0)
    shims = entries or [f for f in funcs.values() if "spawn_unchecked<" in f["name"] and "call_once::{shim" in f["name"]]
    lines, bad = [f"thread_start frame {base} B"], 0
    for ident, name, size, static_bound, measured, symbol, external_bound in rows:
        hits = [f for f in shims if symbol in f["name"]]
        if not hits:
            lines.append(f"{name:20s} size={size:7d} no shim in this ELF (feature off)")
            continue
        depth = max(base + deepest(funcs, f["addr"])[0] for f in hits)
        need = required(max(depth, static_bound) + external_bound, measured)
        ok = static_bound >= depth and size >= need
        bad += not ok
        lines.append(f"{name:20s} size={size:7d} static={depth:7d} table_static={static_bound:7d} external={external_bound:7d} measured={measured:7d} "
                     f"required={need:7d} {'ok' if ok else 'FAIL'}")
    return lines, bad


CALLBACK_RE = re.compile(r"pub const (\w+): CallbackStack = CallbackStack \{(.*?)\};", re.S)


def callback_rows(text):
    """`model::thread_stacks` CallbackStack consts: the stacks the plugin owns for its work inside a game callback."""
    def field(body, name):
        m = re.search(name + r":\s*([^,\n]+),", body)
        expr = m.group(1).strip()
        if '"' in expr or "[" in expr:
            return re.findall(r'"([^"]+)"', expr)
        n = re.match(r"([\d_]+)(?:\s*\*\s*KIB)?$", expr)
        return int(n.group(1).replace("_", "")) * (1024 if "KIB" in expr else 1)
    rows = []
    for m in CALLBACK_RE.finditer(text):
        body = m.group(2) + ","
        on_stack = re.search(r"on_stack:\s*&?\[([^\]]*)\]", body).group(1)
        rows.append({"const": m.group(1), "name": field(body, "name")[0], "bytes": field(body, "bytes"),
                     "static_bound": field(body, "static_bound"), "native_room": field(body, "native_room"),
                     "native_bound": field(body, "native_bound"), "on_stack": re.findall(r'"([^"]+)"', on_stack),
                     "entry": field(body, "entry")[0]})
    return rows


TRAMPOLINE = 16  # training_mod_native_service_on_stack's own frame on the service stack


def check_callbacks(funcs, rows):
    """rc.7 FLAG 6: a game callback the plugin serves on a game thread. What runs on the plugin's own stack must fit it, and
    what stays on the game's stack (the entry's path; the plugin's part is entered through a register, so the walk does not
    follow it) must fit the room measured there. A function the row names but the ELF lacks fails: the plugin's work would
    still be on the game's stack."""
    by_name = {}
    for f in funcs.values():
        by_name.setdefault(f["name"], f)
    lines, bad = [], 0
    for row in rows:
        for name in row["on_stack"]:
            f = by_name.get(name)
            if f is None:
                bad += 1
                lines.append(f"{row['name']:20s} {name}: not in this ELF FAIL")
                continue
            depth = deepest(funcs, f["addr"])[0] + TRAMPOLINE
            need = required(max(depth, row["static_bound"]), 0)
            ok = row["static_bound"] >= depth and row["bytes"] >= need
            bad += not ok
            lines.append(f"{row['name']:20s} {name}: size={row['bytes']:7d} static={depth:7d} table_static={row['static_bound']:7d} "
                         f"required={need:7d} {'ok' if ok else 'FAIL'}")
        f = by_name.get(row["entry"])
        if f is None:
            bad += 1
            lines.append(f"{row['name']:20s} {row['entry']}: not in this ELF FAIL")
            continue
        depth = deepest(funcs, f["addr"])[0]
        need = required(max(depth, row["native_bound"]), 0)
        ok = row["native_bound"] >= depth and need <= row["native_room"]
        bad += not ok
        lines.append(f"{row['name']:20s} {row['entry']} (game stack): static={depth:7d} table_static={row['native_bound']:7d} "
                     f"required={need:7d} room={row['native_room']:7d} {'ok' if ok else 'FAIL'}")
    return lines, bad


HOOK_RE = re.compile(r"#\[(?:skyline::)?hook\(")

# The hook budget from Eden (stream/stack, st-02..st-11, diag 5d21cf2f): the least stack room any hook or callback found at
# entry on a thread stack was 523,536 B (HookId::Other, an 896 KiB thread; the main thread's hooks had >= 1,021,280 B), so a
# path may use (523,536 - 16 KiB) / 1.25. Hooks seen on a fiber stack inside a heap block, whose bottom svcQueryMemory cannot
# show, get a fixed small budget.
THREAD_LIMIT = (523_536 - SDK_RESERVE) * 4 // 5
FIBER_LIMIT = 16 * 1024
FIBER_HOOKS = {"archive_alloc", "ui_pass_calculate", "on_init"}  # ui_archive, ui_pass_calculate, reset_hub sites


def hook_names(src_root):
    """(fn name, file stem) of every `#[skyline::hook]` function under src/runtime."""
    import os
    out = []
    for d, _, files in os.walk(os.path.join(src_root, "src/runtime")):
        for name in sorted(files):
            if not name.endswith(".rs"):
                continue
            lines = open(os.path.join(d, name), encoding="utf-8").read().split("\n")
            for i, line in enumerate(lines):
                # A C-ABI function the game or another plugin calls (callbacks, the native service dispatch, functors).
                m = re.search(r'extern\s+"C"\s+fn\s+([A-Za-z_]\w*)\s*\(', line)
                if m and "fn(" not in line.replace(" ", "")[:line.replace(" ", "").find("fn" + m.group(1))]:
                    out.append((m.group(1), name[:-3]))
                if HOOK_RE.search(line):
                    for nxt in lines[i + 1:i + 8]:
                        m = re.search(r"\bfn\s+([A-Za-z_]\w*)", nxt)
                        if m:
                            out.append((m.group(1), name[:-3]))
                            break
    return out


def hook_roots(funcs, hooks):
    """Function addresses of the hooks: Skyline's hook macro exports each under its bare name (`T cpu_sdi_hook`)."""
    by_name = {f["name"]: f["addr"] for f in funcs.values()}
    roots = {}
    for fn, stem in hooks:
        if fn in by_name:
            roots.setdefault(by_name[fn], (fn, stem))
    return roots


def reachable(funcs, roots):
    """Every function a direct path from a root reaches, with one root that reaches it."""
    seen = {}
    for r in roots:
        stack = [r]
        while stack:
            a = stack.pop()
            if a in seen:
                continue
            seen[a] = r
            stack.extend(funcs[a]["calls"])
    return seen


def hook_budget(funcs, hooks, limit):
    """Lines and failures: every function reachable from a hook whose own frame exceeds `limit`."""
    roots = hook_roots(funcs, hooks)
    seen = reachable(funcs, roots)
    over = sorted((a for a in seen if funcs[a]["frame"] > limit), key=lambda a: -funcs[a]["frame"])
    lines = [f"{len(roots)} hook functions, {len(seen)} reachable functions, limit {limit} B"]
    for a in over:
        lines.append(f"{funcs[a]['frame']:7d} {funcs[a]['name'][:150]}  (from hook {roots[seen[a]][0]})")
    return lines, len(over)


def main():
    elf, cmd = sys.argv[1], sys.argv[2]
    funcs = analyse(elf)
    if cmd == "budget":
        # python3 -I tools/stack_depth.py <elf> budget: every hook's / callback's deepest static path against the stack room
        # measured at entry in Eden ([HookStack], tools/stack_table.py): (least free − 16 KiB) / 1.25 for hooks on thread stacks,
        # FIBER_LIMIT for those that ran on a fiber stack inside a heap block (its bottom cannot be measured). Exit 1 over budget.
        hooks = hook_names(".")
        roots = hook_roots(funcs, hooks)
        bad = 0
        for addr, (name, _) in sorted(roots.items(), key=lambda kv: kv[1][0]):
            depth = deepest(funcs, addr)[0]
            limit = FIBER_LIMIT if name in FIBER_HOOKS else THREAD_LIMIT
            over = depth > limit
            bad += over
            if over or "--all" in sys.argv:
                print(f"{'FAIL' if over else 'ok  '} {depth:7d} / {limit:7d} {name}")
        print(f"{len(roots)} hooks and callbacks; {bad} over budget (thread {THREAD_LIMIT} B, fiber {FIBER_LIMIT} B)")
        sys.exit(1 if bad else 0)
    if cmd == "hooks":
        # python3 -I tools/stack_depth.py <elf> hooks [--limit N] [--deepest K]: frames over N reachable from a hook (exit 1),
        # and the K deepest hooks.
        limit = int(sys.argv[sys.argv.index("--limit") + 1]) if "--limit" in sys.argv else 8192
        hooks = hook_names(".")
        lines, bad = hook_budget(funcs, hooks, limit)
        print("\n".join(lines))
        if "--deepest" in sys.argv:
            k = int(sys.argv[sys.argv.index("--deepest") + 1])
            depths = sorted(((deepest(funcs, a)[0], n) for a, (n, _) in hook_roots(funcs, hooks).items()), reverse=True)
            for d, n in depths[:k]:
                print(f"deepest {d:7d} {n}")
        sys.exit(1 if bad else 0)
    if cmd == "frames":
        n = int(sys.argv[sys.argv.index("--min") + 1]) if "--min" in sys.argv else 4096
        for f in sorted(funcs.values(), key=lambda f: -f["frame"]):
            if f["frame"] < n:
                break
            print(f"{f['frame']:7d} 0x{f['addr']:08x} {f['name'][:200]}")
    elif cmd == "entry":
        rx = re.compile(sys.argv[3])
        for f in funcs.values():
            if rx.search(f["name"]):
                total, path = deepest(funcs, f["addr"])
                print(f"== {total:7d} B  {f['name'][:220]}")
                if "--path" in sys.argv:
                    for a in path:
                        g = funcs[a]
                        print(f"   {g['frame']:7d}  blr={g['indirect']:<3d} {g['name'][:200]}")
    elif cmd == "table":
        path = sys.argv[3] if len(sys.argv) > 3 else "src/model/thread_stacks.rs"
        text = open(path, encoding="utf-8").read()
        lines, bad = check_table(funcs, table_rows(text))
        callback_lines, callback_bad = check_callbacks(funcs, callback_rows(text))
        print("\n".join(lines + callback_lines))
        sys.exit(1 if bad or callback_bad else 0)


if __name__ == "__main__":
    main()
