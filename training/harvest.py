#!/usr/bin/env python3
import argparse
import base64
import json
import socket
import time
from pathlib import Path

DEMOS = [
    ("hcaptcha", "https://accounts.hcaptcha.com/demo"),
    ("recaptcha", "https://google.com/recaptcha/api2/demo"),
]


class Client:
    def __init__(self, data: Path):
        self.socket = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.socket.settimeout(60)
        self.socket.connect(str(data / "ArdiaControl.sock"))
        self.buffer = b""
        self.next_id = 1

    def send(self, method, params, timeout=60):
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


def grid_of(snapshot):
    refs = snapshot.get("refs", [])
    dialog = next((r for r in refs if r.get("role") == "dialog"), None)
    hit = next(
        (
            r
            for r in refs
            if r.get("role") in ("text", "heading")
            and any(word in (r.get("name") or "").lower() for word in ("select", "click", "tiles", "squares"))
        ),
        None,
    )
    instruction = ""
    if hit is not None:
        frame = hit.get("frame")
        instruction = " ".join(
            r.get("name") or ""
            for r in refs
            if r.get("role") in ("text", "heading") and r.get("frame") == frame
        )
    if dialog is None and not instruction:
        return None, refs
    return {
        "box": dialog.get("box") if dialog else None,
        "frame": dialog.get("frame") if dialog else None,
        "instruction": instruction,
    }, refs


def harvest(data: Path, out: Path, rounds: int):
    client = Client(data)
    out.mkdir(parents=True, exist_ok=True)
    tab = client.send("tabs.list", {})[0]["id"]
    rows = []
    for provider, url in DEMOS:
        for index in range(rounds):
            client.send("tabs.navigate", {"tab": tab, "url": url})
            time.sleep(8)
            snapshot = client.send("tabs.snapshot", {"tab": tab})
            checkbox = next(
                (r for r in snapshot.get("refs", []) if r.get("role") == "checkbox"
                and any(word in (r.get("name") or "").lower() for word in ("human", "robot"))),
                None,
            )
            if checkbox is None:
                continue
            box = checkbox["box"]
            client.send("tabs.input", {"tab": tab, "action": "click", "x": box[0] + box[2] / 2, "y": box[1] + box[3] / 2})
            deadline = time.time() + 12
            grid = None
            while time.time() < deadline:
                grid, _ = grid_of(client.send("tabs.snapshot", {"tab": tab}))
                if grid:
                    break
                time.sleep(1)
            if not grid:
                continue
            image = client.send("tabs.screenshot", {"tab": tab})
            if not image.get("data"):
                continue
            case_id = f"{provider}-{index}"
            (out / f"{case_id}.png").write_bytes(base64.b64decode(image["data"]))
            baseline = client.send("tabs.challenge", {"tab": tab})
            record = {
                "id": case_id,
                "provider": provider,
                "url": url,
                "image": f"{case_id}.png",
                "instruction": grid["instruction"],
                "box": grid["box"],
                "baseline_state": baseline.get("state"),
                "baseline_provider": baseline.get("provider"),
            }
            rows.append(record)
            time.sleep(2)
    (out / "harvest.jsonl").write_text("\n".join(json.dumps(row) for row in rows) + "\n")
    print(json.dumps({"cases": len(rows)}))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--data", type=Path, default=Path.home() / ".ardia-proof" / "data")
    parser.add_argument("--out", type=Path, default=Path.home() / ".ardia-proof" / "harvest")
    parser.add_argument("--rounds", type=int, default=2)
    args = parser.parse_args()
    harvest(args.data, args.out, args.rounds)


if __name__ == "__main__":
    main()
