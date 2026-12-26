#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Arne K.
# SPDX-License-Identifier: EUPL-1.2

"""A column with the Git state of each file."""

import json
import os
import subprocess
import sys

NAMES = {"M": "Modified", "T": "Modified", "A": "Added", "D": "Deleted",
         "R": "Renamed", "C": "Added", "?": "New", "!": "Ignored"}


# Git must never load something from the network because a folder was opened.
ENVIRONMENT = {**os.environ, "GIT_ALLOW_PROTOCOL": "", "GIT_NO_LAZY_FETCH": "1"}


def git(folder, *args, settings=()):
    # A downloaded folder can name programs for Git to run. This is one of them, `own_filters`
    # finds the others. Without locks, a Git command in a terminal does not have to wait.
    command = ["git", "-c", "core.fsmonitor=false", *settings, "--no-optional-locks",
               "-C", folder, *args]
    done = subprocess.run(command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                          stderr=subprocess.DEVNULL, timeout=8, env=ENVIRONMENT)
    return os.fsdecode(done.stdout) if done.returncode == 0 else None


def own_filters(folder):
    """Settings that switch off the filters which the repository itself brings."""
    listing = git(folder, "config", "--includes", "--show-scope", "--name-only", "-z",
                  "--get-regexp", r"^filter\..*\.(clean|process|required)$") or ""
    parts = listing.split("\0")
    settings = []
    for scope, name in zip(parts[::2], parts[1::2]):
        if scope in ("local", "worktree"):
            settings += ["-c", name + ("=false" if name.endswith(".required") else "=")]
    return settings


def states(folder):
    """The state of everything in a folder that is not as in the last commit."""
    prefix = git(folder, "rev-parse", "--show-prefix")
    if prefix is None:
        return {}, ""
    prefix = prefix.rstrip("\n")
    listing = git(folder, "status", "--porcelain", "-z", "--ignored",
                  "--ignore-submodules=dirty", "--", ".", settings=own_filters(folder)) or ""
    found, everything = {}, ""
    parts = iter(listing.split("\0"))
    for part in parts:
        if not part:
            continue
        code, path = part[:2], part[3:]
        if code[0] in "RC":
            next(parts, None)  # the old name
        if "U" in code or code in ("AA", "DD"):
            state = "Conflict"
        else:
            state = NAMES.get(code.strip()[:1], "Modified")
            if code[0] in "MTRCD" and code[1] == " ":
                state = "Staged"
        if prefix.startswith(path):
            everything = state  # the folder itself is new or ignored
            continue
        name, _, below = path[len(prefix):].partition("/")
        if below:
            # Only a part of this folder changed.
            if state != "Ignored":
                found[name] = "Changed"
        else:
            found.setdefault(name, state)
    return found, everything


def column(paths):
    known, values = {}, []
    for path in paths:
        folder, name = os.path.split(path)
        if folder not in known:
            known[folder] = states(folder)
        found, everything = known[folder]
        values.append(None if name == ".git" else found.get(name, everything) or None)
    return {"values": values}


def handle(method, params):
    if method == "hello":
        return {"protocol": 1}
    if method == "column":
        return column(params["paths"])
    raise ValueError("unknown method " + method)


sys.stdin.reconfigure(encoding="utf-8")
for line in sys.stdin:
    request = json.loads(line)
    try:
        answer = {"result": handle(request["method"], request["params"])}
    except Exception as error:
        answer = {"error": str(error)}
    print(json.dumps({"id": request["id"], **answer}), flush=True)
