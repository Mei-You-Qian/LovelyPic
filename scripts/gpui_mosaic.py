"""Exercise mosaic analysis inside LovelyPic with GPUI Kit's in-process driver.

cargo build --locked --profile ui-perf -p lovelypic --features ui-driver
python scripts/gpui_mosaic.py [--image example.png]
"""
import argparse
from pathlib import Path
import shutil
import tempfile
import time

from gpui_driver import Driver


def wait_until(ui, element, predicate, timeout=15):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        for item in ui.find(element):
            if item["visible"] and predicate(item):
                return item
        ui("wait 120")
    raise AssertionError(f"Timeout waiting for {element}")


def smoke(exe, image, theme):
    with tempfile.TemporaryDirectory(prefix="mosaic-", dir=exe.parent) as work:
        work = Path(work)
        args = ["--lang=zh", f"--theme={theme}"]
        if image:
            copy = work / ("文字 样本" + image.suffix)
            shutil.copyfile(image, copy)
            args.append(str(copy))
        with Driver(str(exe), work / "profile", *args, size="1120x630") as ui:
            if image:
                ui.one("topbar-tab-1")
                copy.unlink()  # Analysis must use the in-memory document.
            ui.click("topbar-mosaic")
            panel = wait_until(ui, "mosaic-studio", lambda e: int(e["value"]) > 0)
            if image:
                assert panel["label"] == copy.name
            else:
                assert panel["value"] == "2"
            assert not ui.find("topbar-mosaic")
            ui("key ctrl-enter")
            answer = wait_until(ui, "mosaic-result", lambda e: bool(e["value"]), 120)["value"]
            if not image:
                assert answer == "春风又绿江南岸山海2026", "Incorrect sample result"
            ui.click("mosaic-back")
            ui.one("topbar-mosaic")
            assert not ui.find("mosaic-studio")
            if image:
                ui.one("topbar-tab-1")
            ui("key ctrl-shift-m")
            assert ui.one("mosaic-result")["value"] == answer
            ui("key escape")
            ui.one("topbar-mosaic")
            # An unrelated tab cannot inherit the first image's candidates.
            if image:
                ui.click("topbar-add-tab")
            ui.click("welcome-sample-card-0")
            ui.one("topbar-tab-2" if image else "topbar-tab-1")
            ui.click("topbar-mosaic")
            next_panel = wait_until(ui, "mosaic-studio", lambda e: bool(e["label"]))
            assert next_panel["label"] != panel["label"] and not ui.find("mosaic-result")
            ui("key ctrl-shift-m")
            ui.one("topbar-mosaic")
    print("Inline mosaic analysis passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, default=Path("target/ui-perf/lovelypic.exe"))
    parser.add_argument("--image", type=Path, help="A local screenshot with pixelated text")
    parser.add_argument("--theme", choices=["light", "dark"], default="light")
    options = parser.parse_args()
    smoke(options.exe.resolve(), options.image, options.theme)
