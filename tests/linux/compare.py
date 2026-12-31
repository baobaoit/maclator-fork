#!/usr/bin/env python3
"""Compare the speed of translated code between versions of Maclator, on Linux (see docs/CI.md).

    tests/linux/compare.py main .                                  this tree against main
    tests/linux/compare.py . .,MACLATOR_JIT_LOOP_CACHE=0           one optimisation on and off
    tests/linux/compare.py main HEAD~1 . --seconds 120             more versions, more rounds

A version is a Git commit or "." for the working tree, optionally followed by environment settings. The first is
the reference, and it runs twice: the second column shows how far apart two identical builds land.

All versions of one program run at the same time on one core, so a change in the machine's speed hits them alike,
and their CPU times are compared within each round. The figures are medians over the rounds, with their standard
error. Build the guest programs first: tests/linux/check.sh programs
"""
import argparse
import json
import os
from pathlib import Path
import random
import shutil
import statistics
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[2]
WORK = ROOT / "target/linux"
GUEST = WORK / "guest"
REAL = {
    "zlib": [GUEST / "zlib.arm"],
    "sqlite": [GUEST / "sqlite.arm"],
    "lua": [GUEST / "lua.arm", ROOT / "tests/linux/guest/bench.lua"],
}
KERNELS = {k: [GUEST / "kernels.arm", k] for k in
           "fib qsort sieve crc list matmul copy calls nbody str hash vm".split()}


def build(version):
    """The harness built with that version's crates."""
    if version == ".":
        tree, target = ROOT, WORK
    else:
        commit = subprocess.check_output(["git", "rev-parse", "--verify", version + "^{commit}"], cwd=ROOT, text=True).strip()
        tree, target = WORK / "trees" / commit, WORK / "trees" / (commit + "-target")
        if not tree.exists():
            tree.mkdir(parents=True)
            archive = subprocess.Popen(["git", "archive", commit, "crates", "Cargo.toml"], cwd=ROOT, stdout=subprocess.PIPE)
            subprocess.run(["tar", "x", "-C", tree], stdin=archive.stdout, check=True)
            if archive.wait():
                sys.exit(f"git archive {commit} failed")
        # Always today's harness, also for commits that have an older one or none.
        shutil.rmtree(tree / "tests/linux", ignore_errors=True)
        shutil.copytree(ROOT / "tests/linux", tree / "tests/linux")
    command = ["cargo", "build", "--release", "--manifest-path", tree / "tests/linux/Cargo.toml"]
    if "fn request_dispatch" not in (tree / "crates/maclator/src/jit/mod.rs").read_text():
        command.append("--no-default-features")
    done = subprocess.run(command, env={**os.environ, "CARGO_TARGET_DIR": str(target)}, capture_output=True, text=True)
    if done.returncode:
        sys.exit(f"building {version} failed:\n{done.stderr[-3000:]}")
    # A copy, as a later build of the working tree would replace the file.
    binary = target / f"compare-{os.getpid()}"
    shutil.copy2(target / "release/maclator-linux", binary)
    return binary


def one_round(command, core, versions, order):
    """CPU seconds of each version, all started together on one core."""
    running, times = {}, {}
    for i in order.sample(range(len(versions)), len(versions)):
        binary, settings = versions[i]
        process = subprocess.Popen(["taskset", "-c", str(core), binary, "run", *command],
                                   env={**os.environ, **settings}, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        running[process.pid] = i
    while running:
        pid, status, usage = os.wait4(-1, 0)
        if pid in running:
            i = running.pop(pid)
            if status:
                sys.exit(f"{command[0]} failed with version {i + 1}")
            times[i] = usage.ru_utime + usage.ru_stime
    return [times[i] for i in range(len(versions))]


def measure(programs, core, versions, seconds):
    """Runs in a child process per core: rounds of every program until the time is up."""
    order, results = random.Random(core), {name: [] for name in programs}
    end = time.monotonic() + seconds
    while time.monotonic() < end or not all(results.values()):
        for name, command in programs.items():
            results[name].append(one_round([str(c) for c in command], core, versions, order))
    return results


def measure_on_cores(programs, versions, seconds):
    cores = sorted(os.sched_getaffinity(0))
    cores = cores[:-1] or cores  # leave one to the system
    names, children = list(programs), []
    for n, core in enumerate(cores[:len(names)]):
        mine = {name: programs[name] for name in names[n::len(cores)]}
        reader, writer = os.pipe()
        if (pid := os.fork()) == 0:
            code = 1
            try:
                os.close(reader)
                with os.fdopen(writer, "w") as out:
                    json.dump(measure(mine, core, versions, seconds), out)
                code = 0
            except SystemExit as e:
                print(e, file=sys.stderr)
            finally:
                os._exit(code)
        os.close(writer)
        children.append((pid, reader))
    results, failed = {}, False
    for pid, reader in children:
        with os.fdopen(reader) as text:
            data = text.read()
        failed |= os.waitpid(pid, 0)[1] != 0
        if not failed:
            results.update(json.loads(data))
    if failed:
        sys.exit("a measurement failed")
    return {name: results[name] for name in names}


def show(title, results, labels):
    print(f"\n{title:10} {'rounds':>6} {'time':>7} " + " ".join(f"{label:>14}" for label in labels))
    ratios = [[] for _ in labels]
    for name, rounds in results.items():
        cells = []
        for i in range(1, len(labels) + 1):
            values = [r[i] / r[0] for r in rounds]
            middle = statistics.median(values)
            error = 1.253 * statistics.pstdev(values) / len(values) ** 0.5
            ratios[i - 1].append(middle)
            cells.append(f"{(middle - 1) * 100:+7.1f}% ±{error * 100:4.1f}")
        print(f"{name:10} {len(rounds):6} {statistics.median(r[0] for r in rounds) * 1e3:5.0f}ms " + " ".join(cells))
    print(f"{'average':25} " + " ".join(f"{(statistics.geometric_mean(r) - 1) * 100:+7.1f}%      " for r in ratios))


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("versions", nargs="+", metavar="VERSION[,NAME=VALUE...]")
    p.add_argument("--seconds", type=float, default=60, help="measuring time in all (default 60)")
    a = p.parse_args()
    if not (GUEST / "kernels.arm").exists() or not (GUEST / "lua.arm").exists():
        sys.exit("build the guest programs first: tests/linux/check.sh programs")
    binaries, versions = {}, []
    for text in a.versions:
        version, *settings = text.split(",")
        if version not in binaries:
            print(f"building {version}", file=sys.stderr)
            binaries[version] = build(version)
        versions.append((str(binaries[version]), dict(s.split("=", 1) for s in settings)))
    versions.insert(1, versions[0])
    labels = ["same again"] + [t if len(t) <= 14 else "…" + t[-13:] for t in a.versions[1:]]
    print(f"run time compared with {a.versions[0]}; less is faster")
    try:
        show("programs", measure_on_cores(REAL, versions, a.seconds / 2), labels)
        show("kernels", measure_on_cores(KERNELS, versions, a.seconds / 2), labels)
    finally:
        for binary in binaries.values():
            binary.unlink()


if __name__ == "__main__":
    main()
