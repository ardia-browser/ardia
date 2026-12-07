#!/usr/bin/env python3
"""Collect real challenge grids, cropped, without solving them.

Each refresh gives a new grid, so one page visit yields many examples for a
vision model to label.
"""

from __future__ import annotations

import argparse
import base64
import io
import json
import socket
import time
from pathlib import Path

from PIL import Image

DEMOS = {
    "hcaptcha": "https://accounts.hcaptcha.com/demo",
    "recaptcha": "https://google.com/recaptcha/api2/demo",
}


class Client:
    def __init__(self, data: Path):
        self.socket = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.socket.settimeout(180)
        self.socket.connect(str(data / "ArdiaControl.sock"))
        self.buffer = b""
        self.next_id = 1

    def send(self, method, params, timeout=180):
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


def find(snapshot, role, word):
    return next((r for r in snapshot.get("refs", []) if r.get("role") == role and word in (r.get("name") or "").lower()), None)


def instruction(snapshot, frame):
    return " ".join(r.get("name") or "" for r in snapshot.get("refs", []) if r.get("frame") == frame and r.get("role") in ("text", "heading"))


def click(client, tab, box):
    client.send("tabs.input", {"tab": tab, "action": "click", "x": box[0] + box[2] / 2, "y": box[1] + box[3] / 2})


def capture(client, tab, out, provider, index, state):
    from grid_detect import detect_grid

    snapshot = client.send("tabs.snapshot", {"tab": tab})
    dialog = next((r for r in snapshot.get("refs", []) if r.get("role") == "dialog" and r.get("box")), None)
    if dialog is None:
        return None
    shot = client.send("tabs.screenshot", {"tab": tab})
    data = shot.get("data")
    if not data:
        return None
    picture = Image.open(io.BytesIO(base64.b64decode(data))).convert("RGB")
    scale = picture.width / (state.get("viewport") or picture.width)
    found = detect_grid(picture, dialog["box"], scale)
    if found is None:
        return None
    crop = picture.crop(
        tuple(int(value * scale) for value in found["crop"])
    )
    name = f"{provider}-{index:03d}.jpg"
    crop.save(out / "images" / name, quality=92)
    return {
        "image": name,
        "provider": provider,
        "instruction": instruction(snapshot, dialog.get("frame")),
        "rows": found["rows"],
        "cols": found["cols"],
        "box": dialog["box"],
    }


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--providers", default="hcaptcha")
    parser.add_argument("--rounds", type=int, default=30)
    parser.add_argument("--out", default="/tmp/real-grids")
    args = parser.parse_args()

    out = Path(args.out)
    (out / "images").mkdir(parents=True, exist_ok=True)
    client = Client(Path.home() / ".ardia-proof" / "data")
    tab = client.send("tabs.list", {})[0]["id"]
    records = []

    def arm(provider):
        client.send("tabs.navigate", {"tab": tab, "url": DEMOS[provider]})
        time.sleep(8)
        snapshot = client.send("tabs.snapshot", {"tab": tab})
        box = find(snapshot, "checkbox", "robot") or find(snapshot, "checkbox", "human")
        if box is None:
            return None
        clicked = client.send(
            "tabs.input",
            {"tab": tab, "action": "click", "x": box["box"][0] + box["box"][2] / 2, "y": box["box"][1] + box["box"][3] / 2},
        )
        time.sleep(5)
        return {"viewport": (clicked.get("viewport") or {}).get("width")}

    for provider in args.providers.split(","):
        state = arm(provider)
        index = 0
        tries = 0
        while len([row for row in records if row["provider"] == provider]) < args.rounds and tries < args.rounds * 3:
            tries += 1
            if state is None:
                state = arm(provider)
                if state is None:
                    time.sleep(5)
                continue
            snapshot = client.send("tabs.snapshot", {"tab": tab})
            if find(snapshot, "dialog", "") is None:
                state = arm(provider)
                continue
            record = capture(client, tab, out, provider, index, state)
            index += 1
            if record:
                records.append(record)
                print(json.dumps({"got": record["image"], "rows": record["rows"], "cols": record["cols"], "say": record["instruction"][:50]}), flush=True)
            refresh = find(client.send("tabs.snapshot", {"tab": tab}), "button", "new challenge")
            if refresh is None:
                state = arm(provider)
                continue
            click(client, tab, refresh["box"])
            time.sleep(3)
    (out / "harvest.jsonl").write_text("\n".join(json.dumps(row) for row in records) + "\n")
    print(json.dumps({"total": len(records)}))


if __name__ == "__main__":
    main()
