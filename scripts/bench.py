#!/usr/bin/env python3
"""Success test E (docs/GOALS.md): for each corpus page, how long Termantula's
--dump and --extract take to print the page's text, and their peak memory
(RSS), against trafilatura and Mozilla Readability on the same saved page.

Run by hand, never in CI (timings depend on the machine):

    python3 scripts/bench.py                  # print the table
    python3 scripts/bench.py --write          # and write docs/BENCHMARKS.md
    python3 scripts/bench.py --runs 3 --pages rfc9309-robots

Each command runs as its own process, as a person or an agent would run it,
so the times include starting the program (Python's and Node's too). A run
is timed until the program exits, having printed all its text: these
commands print nothing earlier. Network access is cut (the proxy variables
point at a closed port), so a saved page's remote stylesheets fail at once
instead of being fetched: the numbers measure the programs, not the network.
The other tools need installing as the top of scripts/qa.py says; a form
whose tool is missing is left out.
"""

import argparse
import datetime
import importlib.util
import os
import pathlib
import platform
import statistics
import sys
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "docs" / "BENCHMARKS.md"
FORMS = ("dump", "extract", "trafilatura", "readability")
# Nothing listens on port 9 (discard), so connections fail at once.
OFFLINE = {
    name: "http://127.0.0.1:9"
    for name in ("HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy")
}


def load_qa():
    """scripts/qa.py, for its page list and the commands for each form."""
    spec = importlib.util.spec_from_file_location("qa", ROOT / "scripts" / "qa.py")
    qa = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(qa)
    return qa


def run_once(command, env):
    """Runs `command` once: its time in seconds and its peak RSS in MiB, or
    raises RuntimeError if it fails."""
    actions = [
        (os.POSIX_SPAWN_OPEN, 0, os.devnull, os.O_RDONLY, 0),
        (os.POSIX_SPAWN_OPEN, 1, os.devnull, os.O_WRONLY, 0),
        (os.POSIX_SPAWN_OPEN, 2, os.devnull, os.O_WRONLY, 0),
    ]
    start = time.perf_counter()
    try:
        pid = os.posix_spawnp(command[0], command, env, file_actions=actions)
    except OSError as error:
        raise RuntimeError(f"could not start {command[0]}: {error}") from error
    # wait4 gives this child's own resource use; ru_maxrss is in KiB on Linux.
    _, status, usage = os.wait4(pid, 0)
    elapsed = time.perf_counter() - start
    if os.waitstatus_to_exitcode(status) != 0:
        raise RuntimeError(f"{command[0]} exited with status {status}")
    return elapsed, usage.ru_maxrss / 1024


def measure(command, env, runs):
    """The median time and the highest peak RSS over `runs` runs, after one
    run to warm the file cache."""
    run_once(command, env)
    results = [run_once(command, env) for _ in range(runs)]
    return statistics.median(t for t, _ in results), max(m for _, m in results)


def machine():
    """A line saying what the numbers were measured on."""
    cpu = platform.processor() or platform.machine()
    try:
        for line in pathlib.Path("/proc/cpuinfo").read_text().splitlines():
            if line.startswith("model name"):
                cpu = line.split(":", 1)[1].strip()
                break
    except OSError:
        pass
    return f"{cpu}, {os.cpu_count()} CPUs, {platform.system()} {platform.release()}"


def table(rows, forms):
    """A Markdown table: a row per page, time and memory per form."""
    head = "| Page | " + " | ".join(forms) + " |"
    rule = "| --- |" + " ---: |" * len(forms)
    lines = [head, rule]
    for name, cells in rows:
        shown = []
        for form in forms:
            if form in cells:
                seconds, mib = cells[form]
                shown.append(f"{seconds * 1000:.0f} ms, {mib:.0f} MiB")
            else:
                shown.append("–")
        lines.append(f"| {name} | " + " | ".join(shown) + " |")
    return "\n".join(lines)


def main(argv):
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--runs", type=int, default=5, help="timed runs per command (default 5)")
    parser.add_argument("--pages", help="comma-separated page names (default: all with questions)")
    parser.add_argument("--write", action="store_true", help="write docs/BENCHMARKS.md")
    args = parser.parse_args(argv)
    if args.runs < 1:
        parser.error("--runs must be at least 1")

    qa = load_qa()
    questions = qa.json.loads(qa.QUESTIONS.read_text(encoding="utf-8"))["pages"]
    pages = args.pages.split(",") if args.pages else sorted(questions)
    qa.build_binary()

    rows = []
    skipped = set()
    for name in pages:
        cells = {}
        for form in FORMS:
            if form in skipped:
                continue
            command, env = qa.form_command(name, form)
            env = {**(env or os.environ), **OFFLINE}
            try:
                cells[form] = measure(command, env, args.runs)
            except RuntimeError as error:
                print(f"{form} left out: {error}", file=sys.stderr)
                skipped.add(form)
        rows.append((name, cells))
        print(name, file=sys.stderr)
    forms = [form for form in FORMS if form not in skipped]
    result = table(rows, forms)
    print(result)

    if args.write:
        today = datetime.datetime.now(datetime.UTC).date().isoformat()
        OUT.write_text(
            "# Benchmarks\n\n"
            "Success test E in [GOALS.md](GOALS.md): for each corpus page, the time\n"
            "to print its text (the median of "
            f"{args.runs} runs) and the peak memory (RSS),\n"
            "for Termantula's `--dump` and `--extract` and for two other extraction\n"
            "tools on the same saved page. Each runs as its own process, so the\n"
            "times include starting it; network access is cut. Written by\n"
            "`scripts/bench.py` (see it for how); a change that makes a number\n"
            "more than 20% worse needs a reason.\n\n"
            f"Measured {today} on {machine()}.\n\n" + result + "\n",
            encoding="utf-8",
        )
        print(f"written to {OUT}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
