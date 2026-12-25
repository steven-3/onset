#!/usr/bin/env python3
"""Runs every test in the workspace, like `cargo test --workspace`, several programs at a time.

cargo runs the test programs one after another, and most of them wait on a disk or a clock, so the
processor idles. This builds them with cargo, then runs them side by side, each from its package
folder as cargo does. The doc tests run beside them through cargo.

Some run last and one at a time: a test with `harness = false` in its Cargo.toml, because it opens
real windows, and those in ALONE, because their tests have short deadlines.

    python3 scripts/run-tests.py [cargo test options, such as --release]

TEST_JOBS sets how many run at once. The default is a third of the cores, from 2 to 6, since each
program also runs its own tests in parallel. A program prints one result line, or everything it
wrote when it fails. A failure does not stop the others.
"""

import json
import os
import subprocess
import sys
import time
import tomllib
from concurrent.futures import ThreadPoolExecutor, as_completed
from typing import NamedTuple

CARGO = os.environ.get("CARGO", "cargo")
ALONE = {"engine_runtime"}


class Program(NamedTuple):
    name: str
    command: list[str]
    folder: str
    harness: bool
    alone: bool


def has_harness(manifest: str, target: dict) -> bool:
    with open(manifest, "rb") as file:
        tests = tomllib.load(file).get("test", [])
    return "test" not in target["kind"] or all(
        test.get("harness", True) for test in tests if test["name"] == target["name"]
    )


def build(options: list[str]) -> list[Program]:
    done = subprocess.run(
        [CARGO, "test", "--workspace", "--no-run", "--message-format=json-render-diagnostics", *options],
        stdout=subprocess.PIPE,
        text=True,
    )
    if done.returncode:
        sys.exit(done.returncode)
    found = []
    for line in done.stdout.splitlines():
        message = json.loads(line) if line.startswith("{") else {}
        if message.get("reason") != "compiler-artifact":
            continue
        program, manifest = message.get("executable"), message["manifest_path"]
        if program and message["profile"]["test"]:
            harness = has_harness(manifest, message["target"])
            alone = not harness or message["target"]["name"] in ALONE
            name, folder = os.path.basename(program), os.path.dirname(manifest)
            found.append(Program(name, [program], folder, harness, alone))
    if not found:
        sys.exit("run-tests: cargo built no test programs")
    return found


def run(program: Program) -> tuple[Program, int, str, float]:
    started = time.monotonic()
    done = subprocess.run(
        program.command, cwd=program.folder, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT, text=True, errors="replace",
    )
    return program, done.returncode, done.stdout, time.monotonic() - started


def passed(program: Program, code: int, output: str, took: float) -> bool:
    results = [line for line in output.splitlines() if line.startswith("test result")]
    # A harness that ends before its result line has not run its tests, whatever its code.
    if code or (program.harness and not results):
        print(f"\n{program.name}: FAILED exit={code} {took:.1f}s\n{output}", flush=True)
        return False
    print(f"{program.name}: ok {took:.1f}s", *results, sep="\n", flush=True)
    return True


def main() -> None:
    options = sys.argv[1:]
    programs = build(options)
    jobs = int(os.environ.get("TEST_JOBS") or min(6, max(2, (os.cpu_count() or 2) // 3)))
    doc_tests = [CARGO, "test", "--workspace", "--doc", "--quiet", *options]
    together = [Program("doc tests", doc_tests, os.getcwd(), True, False), *(p for p in programs if not p.alone)]
    failed = []
    with ThreadPoolExecutor(jobs) as pool:
        for done in as_completed([pool.submit(run, program) for program in together]):
            if not passed(*done.result()):
                failed.append(done.result()[0].name)
    for program in programs:
        if program.alone and not passed(*run(program)):
            failed.append(program.name)
    print(f"run-tests: {len(programs)} programs and the doc tests, {jobs} at a time")
    if failed:
        sys.exit("run-tests: FAILED: " + ", ".join(sorted(failed)))


if __name__ == "__main__":
    main()
