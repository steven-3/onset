#!/usr/bin/env python3
"""Summarizes speed.sh runs: per side, n, median and p90 release-to-insert, median
key-down-to-first-sample, median polish, the load range seen, and the modes its dictations
were written in, as History recorded them (from load.tsv)."""
import json, glob, os, statistics, sys
out = sys.argv[1]
sides = {}
for path in glob.glob(os.path.join(out, "*-r*", "report.json")):
    name = os.path.basename(os.path.dirname(path)).rsplit("-r", 1)[0]
    report = json.load(open(path))
    for fixture in report["fixtures"]:
        for run in fixture["runs"]:
            if run["status"] != "ok":
                continue
            sides.setdefault(name, []).append(run["timings"])
loads, styles = {}, {}
for line in open(os.path.join(out, "load.tsv")):
    cols = line.rstrip("\n").split("\t")
    name, load = cols[1], cols[2]
    loads.setdefault(name, []).append(float(load.split()[0]))
    if len(cols) > 3:
        styles.setdefault(name, set()).add(cols[3])
def q(values, p):
    values = sorted(v for v in values if v is not None)
    return values[min(len(values) - 1, int(round(p / 100 * (len(values) - 1))))] if values else None
print("side\tn\trel_p50\trel_p90\tpolish_p50\tkeydown_p50\tkeydown_p90\tload_1m\tstyle_modes")
for name, runs in sorted(sides.items()):
    rel = [r.get("release_to_insert_ms") for r in runs]
    pol = [r.get("polish_ms") for r in runs]
    kd = [r.get("key_down_to_first_sample_ms") for r in runs]
    l = loads.get(name, [0])
    seen = " ".join(sorted(styles.get(name, {"-"})))
    print(f"{name}\t{len(runs)}\t{q(rel,50)}\t{q(rel,90)}\t{q(pol,50)}\t{q(kd,50)}\t{q(kd,90)}\t{min(l):.2f}-{max(l):.2f}\t{seen}")
