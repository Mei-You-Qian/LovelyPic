"""End-to-end smoke tests. Build with cargo build -p lovelypic --features ui-driver."""
import argparse
import json
import os
from pathlib import Path
from queue import Empty, Queue
import subprocess
import tempfile
import struct
import zlib
from threading import Thread
import time


class Driver:
    """Line-oriented Kit Driver. Only the spawned debug build sees these commands."""

    def __init__(self, exe, data, *args, size="1440x810"):
        options = {}
        if os.name == "nt":
            info = subprocess.STARTUPINFO()
            info.dwFlags |= subprocess.STARTF_USESHOWWINDOW
            info.wShowWindow = subprocess.SW_HIDE
            options.update(startupinfo=info, creationflags=subprocess.DETACHED_PROCESS)
        if os.environ.get("LOVELYPIC_DRIVER_VERBOSE"):
            print("Launching", exe, args, flush=True)
        self.process = subprocess.Popen(
            [exe, f"--data-dir={data}", *args],
            env=dict(os.environ, GPUI_KIT_DRIVER="stdin", GPUI_KIT_DRIVER_SIZE=size,
                     LOVELYPIC_DISABLE_AUTO_UPDATE="1"),
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, encoding="utf-8",
            **options,
        )
        self.replies = Queue()
        Thread(target=self._read, daemon=True).start()

    def _read(self):
        for line in self.process.stdout:
            self.replies.put(line)
        self.replies.put(None)

    def __enter__(self):
        return self

    def __exit__(self, kind, *_):
        try:
            if kind is None:
                self("quit")
                self.process.stdin.close()
                self.process.wait(timeout=35)
                if self.process.returncode:
                    raise RuntimeError(f"Application exited with {self.process.returncode}")
        finally:
            if self.process.poll() is None:
                self.process.kill()
                self.process.wait(timeout=10)
            self.process.stdin.close()
            self.process.stdout.close()

    def __call__(self, command):
        if os.environ.get("LOVELYPIC_DRIVER_VERBOSE"):
            print(command, flush=True)
        self.process.stdin.write(command + "\n")
        self.process.stdin.flush()
        try:
            line = self.replies.get(timeout=20)
        except Empty as exc:
            raise TimeoutError(f"Timeout on {command}. Use a debug build with ui-driver.") from exc
        if not line:
            raise RuntimeError(f"Driver disconnected during {command}")
        reply = json.loads(line)
        if not reply["ok"]:
            raise RuntimeError(f"{command} failed with {reply}")
        return reply

    def find(self, element):
        return self(f"find id:{element}")["elements"]

    def one(self, element):
        deadline = time.monotonic() + 6
        while time.monotonic() < deadline:
            found = [item for item in self.find(element) if item["visible"]]
            if len(found) == 1:
                return found[0]
            self("wait 60")
        raise AssertionError(f"Expected one visible {element}, found {found}")

    def click(self, element):
        self.one(element)
        self(f"click id:{element}")

    def drag(self, x, y, dx, dy=0):
        self(f"drag {x} {y} to {x+dx} {y+dy} steps=12")


def fixture(path, width=256, height=128):
    """A deterministic PNG with a compact workflow and a multi-page IDAT."""
    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))

    header = struct.pack(">IIBBBBB", width, height, 8, 0, 0, 0, 0)
    line = (bytes(range(256)) * (width // 256 + 1))[:width]
    pixels = (b"\0" + line) * height
    workflow = b'workflow\0{"nodes":[{"id":12,"type":"preview"}],"seed":999}'
    path.write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
                     + chunk(b"tEXt", workflow) + chunk(b"IDAT", zlib.compress(pixels, 0))
                     + chunk(b"IEND", b""))
    return str(path)


def smoke(exe):
    with tempfile.TemporaryDirectory(prefix="lovelypic-driver-") as data:
        with Driver(exe, data, "--lang=en", "--theme=light") as ui:
            ui.click("welcome-sample-card-0")
            ui.one("topbar-tab-1")
            ui.click("bento-input")
            ui("type IDAT")
            field = ui.one("bento-input")
            assert field["value"] == "IDAT" and field["focused"], field
            ui("key ctrl-a")
            ui("key backspace")
            assert ui.one("bento-input")["value"] == ""
            ui.click("v2-block-edit-modal-1")
            ui.one("cem-modal-card")
            ui("key escape")
            assert not ui.find("cem-modal-card")
            ui.click("topbar-add-tab")
            ui.click("welcome-sample-card-1")
            ui.one("topbar-tab-2")
            ui.click("topbar-tab-1")
            for key, index in [(5, 4), (1, 0)]:
                ui(f"key ctrl-{key}")
                assert ui.one(f"rail-tab-btn-{index}")["selected"]
            ui.click("topbar-lang")
            ui.click("topbar-theme")
            ui("wait 300")
            drawer = ui.one("workspace-drawer")["bounds"]
            width = drawer["width"] + 88
            ui.drag(drawer["x"] + drawer["width"], drawer["y"] + 275, 88)
            assert ui.one("workspace-drawer")["bounds"]["width"] == width
        prefs = json.loads((Path(data) / "settings.json").read_text(encoding="utf-8"))
        assert prefs["drawer_width"] == width
        assert prefs["theme"] == "dark" and prefs["lang"] == "zh"

        with Driver(exe, data, "--sample=forensics_lab", "--mode=expert",
                    "--compare=split", "--inspector=forensics") as ui:
            assert ui.one("workspace-drawer")["bounds"]["width"] == width
            canvas = ui.one("canvas-viewport-stage")
            b = canvas["bounds"]
            ui.drag(b["x"] + b["width"]/2, b["y"] + b["height"]/2, 62)
            assert ui.one("canvas-viewport-stage")["value"] != canvas["value"]
            zoom = ui.one("zoom-fit-toggle")["label"]
            ui.click("zoom-in")
            assert ui.one("zoom-fit-toggle")["label"] != zoom
            ui.click("zoom-fit-toggle")
            assert ui.one("zoom-fit-toggle")["label"] == zoom
        with Driver(exe, data, "--lang=en", "--mode=easy", fixture(Path(data)/"editor.png")) as ui:
            ui.click("v2-block-edit-modal-2")
            def editor_text():
                return ui("find role:multiline-text-input")["elements"][0]["value"]
            original = editor_text()
            ui.click("cem-format-json")
            pretty = editor_text()
            assert "\n" in pretty and json.loads(pretty) == json.loads(original)
            ui.click("cem-text-editor")
            ui("key ctrl-z")
            assert editor_text() == original
            ui("key ctrl-y")
            assert editor_text() == pretty
            ui("key ctrl-f")
            assert any(f["focused"] for f in ui("find role:text-input")["elements"])
            ui("key escape")
            ui("key ctrl-a")
            ui("type hello")
            ui("key enter")
            ui("type world")
            assert editor_text() == "hello\nworld"
            ui.click("cem-text-save-btn")
            if ui.find("cem-modal-card"):
                ui("key escape")
            ui.click("v2-block-edit-modal-2")
            assert editor_text() == "hello\nworld"
            ui("key escape")
            ui.click("v2-block-edit-modal-3")
            ui.click("cem-tab-hex")
            ui.one("cem-hex-row-0")
            ui("click id:bento-input within=cem-modal-card nth=1")
            ui("type 0xQ")
            ui.one("bento-error")
            ui("key ctrl-a")
            ui("type 0x1000")
            ui("key enter")
            ui.one("cem-hex-row-4096")
            assert not ui.find("bento-error")
            assert not ui.find("cem-hex-row-0")
            ui("scroll id:cem-hex-row-4096 0 -420")
            assert not ui.find("cem-hex-row-4096")
            ui("key escape")
            ui("key ctrl-4")
            ui.click("v2-opt-open-scanline-modal")
            ui.one("sl-table-row-0")
            ui.click("bento-input")
            ui("type 98")
            ui("key enter")
            assert ui.one("sl-table-row-98")["selected"]
            assert not ui.find("sl-table-row-0")
            ui("scroll id:sl-table-row-98 0 -240")
            ui.one("sl-table-row-106")
        with Driver(exe, data, "--lang=en", str(Path(data)/"editor.png")) as ui:
            ui.click("v2-block-edit-modal-2")
            ui("key escape")
            ui.click("workspace-toggle")
            ui.one("dock-hex")
            cell = ui.one("dock-ascii-column-0")["bounds"]
            ui.drag(cell["x"]+1, cell["y"]+8, 38)
            ui("key ctrl-shift-f")
            ui.one("cem-modal-card")
            query = ui("find id:bento-input within=cem-modal-card")["elements"][0]["value"]
            selected = bytes.fromhex(query.replace("0x", ""))
            assert selected and b"workflow".startswith(selected) and len(selected) < 8, selected
            ui("key escape")
            ui.click("dock-tab-scanlines")
            for index in (1, 3):
                ui.click(f"dock-filter-{index}")
                assert ui.one(f"sl-table-row-{index}")["selected"]
                ui("key escape")
            ui.click("dock-tab-extracted")
            ui.one("dock-deep-search")
            canvas = ui.one("canvas-viewport-stage")["bounds"]
            ui.click("dock-tab-canvas")
            ui.click("dock-tab-canvas")
            assert ui.one("canvas-viewport-stage")["bounds"]["width"] > canvas["width"]
            ui.click("dock-tab-canvas")
            ui.click("dock-tab-canvas")
            assert ui.one("canvas-viewport-stage")["bounds"] == canvas
            ui("drag id:dock-tab-hex to id:dock-tab-inspector steps=20")
            ui("wait 450")
            moved = ui.one("dock-tab-hex")["bounds"]
            assert moved["x"] >= canvas["x"] + canvas["width"]
        with Driver(exe, data, "--lang=en", str(Path(data)/"editor.png")) as ui:
            assert ui.one("workspace-toggle")["selected"]
            assert ui.one("dock-tab-hex")["bounds"] == moved
            ui.click("workspace-reset")
            assert ui.one("dock-tab-hex")["bounds"]["y"] > moved["y"]
            ui.click("workspace-toggle")
            ui.one("workspace-drawer")
        with Driver(exe, data, "--lang=zh", "--theme=dark", "--mode=easy",
                    str(Path(data)/"editor.png"), size="1120x630") as ui:
            def assert_inside(child, parent):
                inner = ui.one(child)["bounds"]
                outer = ui.one(parent)["bounds"]
                for pos, extent in (("x", "width"), ("y", "height")):
                    assert outer[pos] <= inner[pos], (child, inner, outer)
                    assert inner[pos] + inner[extent] <= outer[pos] + outer[extent], (child, inner, outer)

            ui.click("v2-block-edit-modal-2")
            ui.click("cem-format-json")
            assert_inside("cem-text-save-btn", "cem-modal-card")
            ui("key escape")
            ui.click("workspace-toggle")
            assert_inside("dock-ascii-column-8", "dock-hex")
            # The dock headers also have a zoom-in button for maximizing their panels.
            zoom_in = "zoom-in within=canvas-viewport-stage"
            assert_inside(zoom_in, "canvas-viewport-stage")
            before = ui.one("zoom-fit-toggle")["label"]
            ui.click(zoom_in)
            assert ui.one("zoom-fit-toggle")["label"] != before
    print("GPUI Driver smoke tests passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", nargs="?", type=Path, default=Path("target/debug/lovelypic"))
    smoke(parser.parse_args().exe)
