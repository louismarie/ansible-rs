#!/usr/bin/env python3
"""Compare the release CLI with ansible-playbook on the same local input."""

import argparse
import json
import os
import re
import shutil
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

REPO = Path(__file__).resolve().parents[1]
NAME = "ansible-rs"
REFERENCE = "ansible-playbook"


def inputs(root):
    (root / "inventory.ini").write_text("[web]\n" + "".join(f"web{i:04d}\n" for i in range(1000)))
    shutil.copyfile(REPO / "examples/site.yml", root / "site.yml")
    args = ["-i", "inventory.ini", "site.yml"]
    return {
        "ansible-rs": ["plan", *args, "--json"],
        "ansible-playbook": [*args, "--list-hosts", "--list-tasks"],
    }


def check(root, outputs):
    plan = json.loads(outputs["ansible-rs"])
    upstream = outputs["ansible-playbook"].decode()
    hosts = sorted(re.findall(r"^\s*(web\d+)\s*$", upstream, re.M))
    tasks = re.findall(r"^\s*(Show the target)\s+TAGS:", upstream, re.M)
    play, = plan["plays"]
    selected = [task["name"] for task in play["tasks"] if task["selected"]]
    if hosts != [f"web{i:04d}" for i in range(1000)] or hosts != sorted(play["matched_hosts"]):
        raise ValueError("Host lists differ")
    if tasks != selected or tasks != ["Show the target"]:
        raise ValueError("Task names differ")
    return {"matched_hosts": len(hosts), "tasks": tasks}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=REPO / "target/release" / NAME)
    parser.add_argument("--out", type=Path, default=REPO / "target/benchmark")
    args = parser.parse_args()
    programs = {NAME: str(args.binary.resolve()), REFERENCE: REFERENCE}
    os.environ.update(LC_ALL="C.UTF-8", LANG="C.UTF-8", ANSIBLE_NOCOLOR="1")
    version = subprocess.check_output([REFERENCE, "--version"], text=True).splitlines()[0]
    timings = {name: [] for name in programs}
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        commands = inputs(root)
        for trial in range(11):
            outputs = {}
            order = list(programs) if trial % 2 == 0 else list(reversed(programs))
            for name in order:
                command = [programs[name], *commands[name]]
                start = time.perf_counter_ns()
                outputs[name] = subprocess.check_output(command, cwd=root)
                elapsed = time.perf_counter_ns() - start
                if trial:
                    timings[name].append(elapsed)
            checked = check(root, outputs)
    result = {
        "source": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=REPO, text=True).strip(),
        "reference": version, "args": commands, "verified": checked, "warmups": 1,
        "wall_ns": timings, "median_ms": {
            name: statistics.median(values) / 1e6 for name, values in timings.items()
        },
    }
    args.out.mkdir(parents=True, exist_ok=True)
    (args.out / "comparison.json").write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
