#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Arne K.
# SPDX-License-Identifier: EUPL-1.2

"""Writes and checks files with checksums, in the format of sha256sum."""

import hashlib
import json
import os
import sys

KINDS = {"SHA-256": "sha256", "SHA-512": "sha512", "MD5": "md5"}


def checksum(path, kind):
    value = hashlib.new(kind)
    with open(path, "rb") as file:
        while data := file.read(1 << 20):
            value.update(data)
    return value.hexdigest()


def new_file(folder, name, ending):
    """Never replaces a file."""
    number = 1
    while True:
        path = os.path.join(folder, name + (f" {number}" if number > 1 else "") + ending)
        try:
            return path, open(path, "x", encoding="utf-8", newline="\n")
        except FileExistsError:
            number += 1


def make(paths, folder, answer):
    if answer is None:
        return {"ask": {"text": "Which kind of checksum?", "choices": list(KINDS)}}
    kind = KINDS[answer]
    lines = []
    for path in paths:
        name = os.path.relpath(path, folder).replace(os.sep, "/")
        # A line that starts with a backslash has signs that are written in another way.
        written = name.replace("\\", "\\\\").replace("\n", "\\n")
        mark = "\\" if written != name else ""
        lines.append(f"{mark}{checksum(path, kind)}  {written}\n")
    name = os.path.basename(paths[0]) if len(paths) == 1 else "checksums"
    path, file = new_file(folder, name, "." + kind)
    with file:
        file.writelines(lines)
    return {"select": [path], "message": f"Wrote {os.path.basename(path)}"}


def check(paths):
    fine, wrong = 0, []
    for path in paths:
        kind = path.rsplit(".", 1)[1].lower()
        with open(path, encoding="utf-8") as file:
            for line in file.read().split("\n"):
                if not line.strip():
                    continue
                wanted, _, name = line.lstrip("\\").partition(" ")
                name = name[1:]
                if line.startswith("\\"):
                    parts = name.split("\\\\")
                    name = "\\".join(part.replace("\\n", "\n") for part in parts)
                try:
                    found = checksum(os.path.join(os.path.dirname(path), name), kind)
                except OSError:
                    found = None
                if found == wanted.lower():
                    fine += 1
                else:
                    wrong.append(name)
    if wrong:
        more = f" and {len(wrong) - 3} more" if len(wrong) > 3 else ""
        raise ValueError("changed or missing: " + ", ".join(wrong[:3]) + more)
    if not fine:
        raise ValueError("there are no checksums in this file")
    return {"message": "1 file is unchanged" if fine == 1 else f"All {fine} files are unchanged"}


def handle(method, params):
    if method == "hello":
        return {"protocol": 1}
    if method == "action" and params["action"] == "make":
        return make(params["paths"], params["dir"], params.get("answer"))
    if method == "action" and params["action"] == "check":
        return check(params["paths"])
    raise ValueError("unknown method " + method)


sys.stdin.reconfigure(encoding="utf-8")
for line in sys.stdin:
    request = json.loads(line)
    try:
        answer = {"result": handle(request["method"], request["params"])}
    except Exception as error:
        answer = {"error": str(error)}
    print(json.dumps({"id": request["id"], **answer}), flush=True)
