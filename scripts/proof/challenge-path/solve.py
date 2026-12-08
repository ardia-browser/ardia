#!/usr/bin/env python3
import argparse
import base64
import json
import socket
import sys
import time
from pathlib import Path

ROUNDS = 3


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
            event = self.read_line(deadline)
            if event is None:
                raise TimeoutError(method)
            if "event" in event or event.get("id") != request_id:
                continue
            if "error" in event:
                raise RuntimeError(f"{method}: {event['error']}")
            return event.get("result")

    def read_line(self, deadline):
        while b"\n" not in self.buffer:
            left = deadline - time.time()
            if left <= 0:
                return None
            self.socket.settimeout(left)
            chunks = self.socket.recv(1 << 20)
            if not chunks:
                return None
            self.buffer += chunks
        line, self.buffer = self.buffer.split(b"\n", 1)
        return json.loads(line) if line.strip() else self.read_line(deadline)


def image_width(data: bytes):
    if data[:2] == b"\xff\xd8":
        i = 2
        while i + 9 < len(data):
            if data[i] != 0xFF:
                i += 1
                continue
            marker = data[i + 1]
            length = int.from_bytes(data[i + 2 : i + 4], "big")
            if marker in (0xC0, 0xC1, 0xC2):
                return int.from_bytes(data[i + 7 : i + 9], "big")
            i += 2 + length
        return None
    if data[:8] == b"\x89PNG\r\n\x1a\n":
        return int.from_bytes(data[16:20], "big")
    return None


def drag(client, session, start, end, steps):
    x0, y0 = start
    x1, y1 = end
    press = {"type": "mousePressed", "x": x0, "y": y0, "button": "left", "buttons": 1, "clickCount": 1}
    client.send("devtools.send", {"session": session, "method": "Input.dispatchMouseEvent", "params": press})
    for step in range(1, steps + 1):
        point = {"type": "mouseMoved", "x": x0 + (x1 - x0) * step / steps, "y": y0 + (y1 - y0) * step / steps, "button": "left", "buttons": 1}
        client.send("devtools.send", {"session": session, "method": "Input.dispatchMouseEvent", "params": point})
    release = {"type": "mouseReleased", "x": x1, "y": y1, "button": "left", "clickCount": 1}
    client.send("devtools.send", {"session": session, "method": "Input.dispatchMouseEvent", "params": release})


def apply(client, tab, actions):
    attached = None
    for action in actions:
        kind = action.get("type")
        if kind == "inputClickName":
            rows = client.send("tabs.snapshot", {"tab": tab})["refs"]
            match = next((r for r in rows if (r.get("name") or "").lower() == action["name"].lower()), None)
            if match is None:
                raise SystemExit(f"no element named {action['name']}")
            box = match["box"]
            client.send("tabs.input", {"tab": tab, "action": "click", "x": box[0] + box[2] / 2, "y": box[1] + box[3] / 2})
        elif kind == "clickName":
            rows = client.send("tabs.snapshot", {"tab": tab})["refs"]
            match = next((r for r in rows if (r.get("name") or "").lower() == action["name"].lower()), None)
            if match is None:
                raise SystemExit(f"no element named {action['name']}")
            client.send("tabs.click", {"tab": tab, "ref": match["ref"]})
        elif kind == "click":
            client.send("tabs.input", {"tab": tab, "action": "click", "x": action["x"], "y": action["y"]})
        elif kind == "drag":
            if attached is None:
                attached = client.send("devtools.attach", {"tab": tab})["session"]
            drag(client, attached, action["from"], action["to"], int(action.get("steps", 12)))
        else:
            raise SystemExit(f"unknown action {kind}")
    if attached is not None:
        client.send("devtools.detach", {"session": attached})


def solve(data: Path, tab: str, out: Path, wait: int):
    out.mkdir(parents=True, exist_ok=True)
    stale = sorted(path.name for path in out.glob("actions-*.json"))
    if stale:
        raise SystemExit(f"{out} already holds action files from an earlier run ({', '.join(stale)}); pass a fresh --out")
    client = Client(data)
    reloads = 0
    for round_number in range(ROUNDS):
        found = client.send("tabs.challenge", {"tab": tab})
        (out / f"probe-{round_number}.json").write_text(json.dumps(found, indent=2))
        if found.get("state") == "solved":
            print("solved", flush=True)
            return 0
        if not found.get("present"):
            print("no challenge", flush=True)
            return 1
        if reloads == 0 and "auto_timeout" in (found.get("frame") or ""):
            url = client.send("tabs.get", {"tab": tab}).get("url") or ""
            if url:
                client.send("tabs.navigate", {"tab": tab, "url": url})
                reloads = 1
                time.sleep(3)
                continue
        snapshot = client.send("tabs.snapshot", {"tab": tab})
        shot = client.send("tabs.screenshot", {"tab": tab})
        if shot.get("data"):
            image = base64.b64decode(shot["data"])
            (out / f"page-{round_number}.jpg").write_bytes(image)
            width = image_width(image)
            viewport = (snapshot.get("viewport") or [0])[0]
            (out / f"page-{round_number}.json").write_text(
                json.dumps({"imageWidth": width, "cssWidth": viewport, "scale": (width / viewport) if viewport else None}, indent=2)
            )
        actions_file = out / f"actions-{round_number}.json"
        deadline = time.time() + wait
        while not actions_file.exists() and time.time() < deadline:
            time.sleep(1)
        if not actions_file.exists():
            print(f"no actions for round {round_number}", flush=True)
            return 1
        actions = json.loads(actions_file.read_text())
        (out / f"actions-{round_number}-used.json").write_text(json.dumps(actions, indent=2))
        apply(client, tab, actions)
        time.sleep(3)
    found = client.send("tabs.challenge", {"tab": tab})
    (out / "probe-final.json").write_text(json.dumps(found, indent=2))
    if found.get("state") == "solved":
        print("solved", flush=True)
        return 0
    print("not solved", found.get("state"), flush=True)
    return 1


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--data", type=Path, default=Path.home() / ".ardia-proof" / "data")
    parser.add_argument("--tab", required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--wait", type=int, default=180)
    args = parser.parse_args()
    return solve(args.data, args.tab, args.out, args.wait)


if __name__ == "__main__":
    sys.exit(main())
