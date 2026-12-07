#!/usr/bin/env python3
"""Run the shipped helper against live providers, five times each.

Answers come from scripts/local-challenge/sidecar.py itself, so a run here is
the same code the app spawns. Clicks go through the app socket as real input.
"""

from __future__ import annotations

import argparse
import base64
import io
import json
import random
import socket
import sys
import time
from pathlib import Path

from PIL import Image

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "scripts" / "local-challenge"))

PROVIDERS = {
    "hcaptcha": "https://accounts.hcaptcha.com/demo",
    "recaptcha": "https://google.com/recaptcha/api2/demo",
    "turnstile": "https://nopecha.com/demo/turnstile",
}


class Client:
    def __init__(self, data: Path):
        self.socket = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.socket.settimeout(120)
        self.socket.connect(str(data / "ArdiaControl.sock"))
        self.buffer = b""
        self.next_id = 1

    def send(self, method, params, timeout=120):
        request_id = self.next_id
        self.next_id += 1
        self.socket.settimeout(timeout)
        self.socket.sendall(json.dumps({"id": request_id, "method": method, "params": params}).encode() + b"\n")
        deadline = time.time() + timeout
        while True:
            line = self.read_line(deadline)
            if line is None:
                raise TimeoutError(method)
            if "event" in line or line.get("id") != request_id:
                continue
            if "error" in line:
                raise RuntimeError(f"{method}: {line['error']}")
            return line.get("result")

    def read_line(self, deadline):
        while b"\n" not in self.buffer:
            left = deadline - time.time()
            if left <= 0:
                return None
            self.socket.settimeout(left)
            chunk = self.socket.recv(1 << 20)
            if not chunk:
                return None
            self.buffer += chunk
        line, self.buffer = self.buffer.split(b"\n", 1)
        return json.loads(line) if line.strip() else self.read_line(deadline)


def text_of(refs, frame):
    return " ".join(r.get("name") or "" for r in refs if r.get("frame") == frame and r.get("role") in ("text", "heading"))


def challenge_parts(snapshot):
    dialog = next((r for r in snapshot.get("refs", []) if r.get("role") == "dialog" and r.get("box")), None)
    if dialog is None:
        return None
    return {"box": dialog["box"], "frame": dialog.get("frame"), "text": text_of(snapshot.get("refs", []), dialog.get("frame"))}


def grid_shape(text: str) -> tuple[int, int]:
    return 3, 3


def target_of(text: str) -> str:
    for marker in ("with ", "containing ", "showing "):
        if marker in text.lower():
            return text.lower().split(marker)[-1].strip(" .")
    return text.strip()


def click_point(client, tab, x, y):
    client.send("tabs.input", {"tab": tab, "action": "click", "x": x, "y": y})


def press_button(client, tab, names):
    snapshot = client.send("tabs.snapshot", {"tab": tab})
    for ref in snapshot.get("refs", []):
        name = (ref.get("name") or "").lower()
        if ref.get("role") == "button" and any(word in name for word in names):
            box = ref.get("box")
            if box:
                click_point(client, tab, box[0] + box[2] / 2, box[1] + box[3] / 2)
                return name
    return None


def crop(client, tab, box, viewport_width):
    from grid_detect import detect_grid

    shot = client.send("tabs.screenshot", {"tab": tab})
    data = shot.get("data")
    if not data:
        return None, None
    image = Image.open(io.BytesIO(base64.b64decode(data))).convert("RGB")
    scale = image.width / (viewport_width or image.width)
    found = detect_grid(image, box, scale)
    if found is None:
        return None, None
    left, top, right, bottom = found["crop"]
    crop_box = image.crop((int(left * scale), int(top * scale), int(right * scale), int(bottom * scale)))
    return crop_box, found


def run(client, tab, sidecar, provider, url, rounds, null_baseline):
    results = []
    for index in range(rounds):
        client.send("tabs.navigate", {"tab": tab, "url": url})
        time.sleep(7)
        snapshot = client.send("tabs.snapshot", {"tab": tab})
        checkbox = next(
            (
                r
                for r in snapshot.get("refs", [])
                if r.get("role") == "checkbox" and any(w in (r.get("name") or "").lower() for w in ("human", "robot", "verify"))
            ),
            None,
        )
        if checkbox is None:
            results.append({"provider": provider, "round": index, "outcome": "no checkbox"})
            time.sleep(3)
            continue
        box = checkbox["box"]
        clicked = client.send("tabs.input", {"tab": tab, "action": "click", "x": box[0] + box[2] / 2, "y": box[1] + box[3] / 2})
        viewport = (clicked.get("viewport") or {}).get("width")
        deadline = time.time() + 14
        parts = None
        while time.time() < deadline:
            snapshot = client.send("tabs.snapshot", {"tab": tab})
            parts = challenge_parts(snapshot)
            if parts:
                break
            time.sleep(1)
        if not parts:
            probe = client.send("tabs.challenge", {"tab": tab})
            results.append({"provider": provider, "round": index, "outcome": "no grid", "state": probe.get("state")})
            time.sleep(3)
            continue
        target = target_of(parts["text"])
        image, found = crop(client, tab, parts["box"], viewport)
        if image is None or found is None:
            results.append({"provider": provider, "round": index, "outcome": "no screenshot"})
            continue
        rows, cols = found["rows"], found["cols"]
        path = Path(f"/tmp/live-{provider}-{index}.png")
        image.save(path)
        if null_baseline:
            cells = sorted(random.sample(range(rows * cols), 2))
            answer = {"cells": cells, "text": "null"}
        else:
            answer = sidecar.answer({"image": str(path), "rows": rows, "cols": cols, "target": target})
        left, top, right, bottom = found["crop"]
        for cell in answer.get("cells") or []:
            row, col = divmod(int(cell), cols)
            click_point(
                client,
                tab,
                left + (col + 0.5) * (right - left) / cols,
                top + (row + 0.5) * (bottom - top) / rows,
            )
            time.sleep(0.35)
        button = press_button(client, tab, ("verify", "next", "submit"))
        time.sleep(6)
        probe = client.send("tabs.challenge", {"tab": tab})
        results.append(
            {
                "provider": provider,
                "round": index,
                "instruction": parts["text"][:90],
                "target": target,
                "cells": answer.get("cells"),
                "button": button,
                "state": probe.get("state"),
                "outcome": "solved" if probe.get("state") == "solved" else "open",
            }
        )
        time.sleep(3)
    return results


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--model", required=True)
    parser.add_argument("--rounds", type=int, default=5)
    parser.add_argument("--providers", default=",".join(PROVIDERS))
    parser.add_argument("--null", action="store_true")
    parser.add_argument("--out", default="/tmp/live-matrix.json")
    args = parser.parse_args()

    from sidecar import Sidecar

    sidecar = Sidecar(args.model)
    client = Client(Path.home() / ".ardia-proof" / "data")
    tab = client.send("tabs.list", {})[0]["id"]
    everything = []
    for provider in args.providers.split(","):
        rows = run(client, tab, sidecar, provider, PROVIDERS[provider], args.rounds, args.null)
        everything.extend(rows)
        solved = sum(1 for row in rows if row.get("outcome") == "solved")
        print(json.dumps({"provider": provider, "solved": solved, "of": len(rows)}), flush=True)
    Path(args.out).write_text(json.dumps(everything, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
