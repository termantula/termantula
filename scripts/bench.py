#!/usr/bin/env python3
"""Success test E (docs/GOALS.md): for each corpus page, how long Termantula
takes to show the page's text (in the viewer) or print it (--dump and
--extract), and its peak memory (RSS), against trafilatura and Mozilla
Readability on the same saved page.

Run by hand, never in CI (timings depend on the machine):

    python3 scripts/bench.py                  # print the table
    python3 scripts/bench.py --write          # and write docs/BENCHMARKS.md
    python3 scripts/bench.py --runs 3 --pages rfc9309-robots

Each command runs as its own process, as a person or an agent would run it,
so the times include starting the program (Python's and Node's too). A run
of a command is timed until it exits, having printed all its text: these
print nothing earlier. The viewer runs in an 80x24 pseudo-terminal, with its
data in a fresh folder, and is timed until a word from the page's text is on
screen; then it is quit, and its peak memory is what it had used by then.
It draws images as half blocks, since asking the terminal what it can draw
would wait for an answer that never comes. Network access is cut (the proxy variables
point at a closed port), so a saved page's remote stylesheets fail at once
instead of being fetched: the numbers measure the programs, not the network.
The other tools need installing as the top of scripts/qa.py says; a form
whose tool is missing is left out.
"""

import argparse
import datetime
import fcntl
import importlib.util
import os
import pathlib
import platform
import re
import select
import statistics
import struct
import subprocess
import sys
import tempfile
import termios
import textwrap
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "docs" / "BENCHMARKS.md"
FORMS = ("viewer", "dump", "extract", "trafilatura", "readability")
# The viewer's terminal, and how long it may take to show the page.
VIEWER_SIZE = (24, 80)
VIEWER_TIMEOUT = 30
# Escape sequences in what the viewer writes: CSI (`ESC [ ... letter`), and
# OSC (`ESC ] ... BEL` or `ESC ] ... ESC \`), and two-byte ones.
ESCAPES = re.compile(rb"\x1b\[[0-?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|\x1b[@-_]")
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


def marker(qa, name):
    """A word the viewer shows when page `name`'s text is on screen: the
    first of six letters or more in the top of its dump that is not in its
    file's path or its title, which the viewer shows in its bars first."""
    command, env = qa.form_command(name, "dump")
    dump = subprocess.run(
        command, capture_output=True, text=True, check=False, env={**(env or os.environ), **OFFLINE}
    ).stdout
    path = str(qa.CORPUS / f"{name}.html").lower()
    title = re.search(
        r"<title[^>]*>(.*?)</title>", qa.page_text(name, "html"), re.DOTALL | re.IGNORECASE
    )
    seen_early = path + (title.group(1).lower() if title else "")
    top = dump.splitlines()[: VIEWER_SIZE[0] - 4]
    for word in re.findall(r"[A-Za-z]{6,}", "\n".join(top)):
        if word.lower() not in seen_early:
            return word
    raise RuntimeError(f"no word to wait for on {name}")


def viewer_once(command, env, word):
    """Runs the viewer in a pseudo-terminal until `word` is on screen, then
    quits it: the time until then in seconds and its peak RSS in MiB."""
    main, side = os.openpty()
    rows, columns = VIEWER_SIZE
    fcntl.ioctl(side, termios.TIOCSWINSZ, struct.pack("HHHH", rows, columns, 0, 0))
    start = time.perf_counter()
    try:
        # A session of its own, so the pseudo-terminal is its terminal.
        process = subprocess.Popen(
            command, stdin=side, stdout=side, stderr=side, env=env, start_new_session=True
        )
        pid = process.pid
    except OSError as error:
        raise RuntimeError(f"could not start {command[0]}: {error}") from error
    finally:
        os.close(side)
    seen = b""
    shown_at = None
    deadline = start + VIEWER_TIMEOUT
    target = word.encode()
    # Read what it draws, without escape sequences, until the word is there;
    # then press q and read on until it exits, so it never blocks writing.
    while time.perf_counter() < deadline:
        ready, _, _ = select.select([main], [], [], 0.5)
        if not ready:
            continue
        try:
            chunk = os.read(main, 65536)
        except OSError:  # the viewer has exited
            break
        if not chunk:
            break
        if shown_at is None:
            seen = ESCAPES.sub(b"", seen[-200:] + chunk)
            if target in seen:
                shown_at = time.perf_counter() - start
                os.write(main, b"q")
    if shown_at is None:
        os.kill(pid, 9)
    _, status, usage = os.wait4(pid, 0)
    process.returncode = os.waitstatus_to_exitcode(status)  # reaped here, not by Popen
    os.close(main)
    if shown_at is None:
        raise RuntimeError(f"the viewer did not show {word!r} within {VIEWER_TIMEOUT} s")
    if os.waitstatus_to_exitcode(status) != 0:
        raise RuntimeError(f"the viewer exited with status {status}")
    return shown_at, usage.ru_maxrss / 1024


def measure(once, runs):
    """The median time and the highest peak RSS over `runs` runs of `once`,
    after one run to warm the file cache."""
    once()
    results = [once() for _ in range(runs)]
    return statistics.median(t for t, _ in results), max(m for _, m in results)


def viewer_command(qa, name, home):
    """The viewer on page `name`, with its data kept in `home` (not the
    user's), and images in half blocks: asking the terminal which protocol
    it has would wait for an answer a pseudo-terminal never gives."""
    env = {
        **os.environ,
        **OFFLINE,
        "HOME": home,
        "XDG_DATA_HOME": f"{home}/data",
        "XDG_CONFIG_HOME": f"{home}/config",
        "XDG_CACHE_HOME": f"{home}/cache",
        "XDG_STATE_HOME": f"{home}/state",
        "TERM": "xterm-256color",
    }
    command = [str(qa.BINARY), "--images", "blocks", str(qa.CORPUS / f"{name}.html")]
    return command, env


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
    home = tempfile.mkdtemp(prefix="termantula-bench-")
    for name in pages:
        cells = {}
        for form in FORMS:
            if form in skipped:
                continue
            try:
                if form == "viewer":
                    command, env = viewer_command(qa, name, home)
                    word = marker(qa, name)

                    def once(command=command, env=env, word=word):
                        return viewer_once(command, env, word)
                else:
                    command, env = qa.form_command(name, form)
                    env = {**(env or os.environ), **OFFLINE}

                    def once(command=command, env=env):
                        return run_once(command, env)

                cells[form] = measure(once, args.runs)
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
            + textwrap.fill(
                "Success test E in [GOALS.md](GOALS.md): for each corpus page, the time "
                "until its text is on screen in the viewer (80x24) or printed (the "
                f"median of {args.runs} runs), and the peak memory (RSS), for Termantula "
                "and for two other extraction tools on the same saved page. Each runs "
                "as its own process, so the times include starting it; network access "
                "is cut. Written by `scripts/bench.py` (see it for how); a change that "
                "makes a number more than 20% worse needs a reason. On a shared "
                "machine, such as a cloud session's, runs vary by 20-40%: compare a "
                "change with a run made just before it on the same machine, not with "
                "this table.",
                width=76,
            )
            + "\n\n"
            + textwrap.fill(f"Measured {today} on {machine()}.", width=76)
            + "\n\n"
            + result
            + "\n",
            encoding="utf-8",
        )
        print(f"written to {OUT}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
