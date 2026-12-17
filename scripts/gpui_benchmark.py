"""Compare two optimized, Driver-enabled LovelyPic builds on Windows."""
import argparse
import ctypes
import json
from pathlib import Path
import statistics
import tempfile
import time

from gpui_driver import Driver, fixture


class Counters(ctypes.Structure):
    _fields_ = [("size", ctypes.c_uint32), ("faults", ctypes.c_uint32),
                ("peak", ctypes.c_size_t), ("working", ctypes.c_size_t),
                ("rest", ctypes.c_size_t * 6)]


def snapshot(ui):
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    handle = ctypes.c_void_p(int(ui.process._handle))
    times = [ctypes.c_uint64() for _ in range(4)]
    mem = Counters(size=ctypes.sizeof(Counters))
    if not kernel.GetProcessTimes(handle, *(ctypes.byref(t) for t in times)):
        raise ctypes.WinError(ctypes.get_last_error())
    if not kernel.K32GetProcessMemoryInfo(handle, ctypes.byref(mem), mem.size):
        raise ctypes.WinError(ctypes.get_last_error())
    return time.perf_counter(), sum(t.value for t in times[2:]) / 10000, mem.working / 2**20


def measure(ui, actions):
    # The latency includes Driver dispatch and application work. It is not FPS.
    start, cpu, _ = snapshot(ui)
    actions()
    end, total, working = snapshot(ui)
    return {"wall_ms": round((end-start)*1000, 2), "cpu_ms": round(total-cpu, 2),
            "working_mib": round(working, 2)}


def sample(exe, png):
    result = {}
    with tempfile.TemporaryDirectory(prefix="lovelypic-perf-") as tmp:
        with Driver(exe, tmp, "--lang=en", "--theme=light", png) as ui:
            ui.one("canvas-viewport-stage")
            ui("wait 600")
            result["idle"] = measure(ui, lambda: time.sleep(2))
            zoom = ui.one("zoom-fit-toggle")["label"]

            def zoom_cycle():
                for delta in (45, -45):
                    for _ in range(12):
                        ui(f"scroll id:canvas-viewport-stage 0 {delta}")

            result["zoom"] = measure(ui, zoom_cycle)
            assert ui.one("zoom-fit-toggle")["label"] != zoom
            ui.click("v2-block-edit-modal-3")
            ui.click("cem-tab-hex")
            row = ui.one("cem-hex-row-0")["bounds"]
            x, y = row["x"]+100, row["y"]+80

            def hex_scroll():
                for _ in range(24):
                    ui(f"scroll {x} {y} 0 -210")

            result["hex"] = measure(ui, hex_scroll)
            assert not ui.find("cem-hex-row-0")
        with Driver(exe, tmp, "--sample=bouncing_apng", "--lang=en") as ui:
            ui.click("apng-play-pause")
            ui("wait 300")
            assert ui.one("apng-play-pause")["selected"]
            # Hidden windows only paint when the Driver pumps the frame loop.
            result["apng"] = measure(ui, lambda: ui("wait 2000"))
            assert ui.one("apng-play-pause")["selected"]
            # Check the image outside the timed section. The sample advances every 90 ms.
            def capture():
                path = Path(tmp) / "frame.png"
                ui(f'screenshot "{path.as_posix()}"')
                return path.read_bytes()

            first = capture()
            ui("wait 110")
            assert capture() != first, "APNG did not advance during playback"
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build-dir", type=Path, default=Path("target/ui-perf"))
    parser.add_argument("--rounds", type=int, default=3)
    options = parser.parse_args()
    if options.rounds < 1:
        parser.error("--rounds must be at least 1")
    names = ["official", "fast"]
    runs = {name: [] for name in names}
    with tempfile.TemporaryDirectory() as tmp:
        png = fixture(Path(tmp)/"large.png", 3072, 2048)
        for i in range(options.rounds):
            for name in names[::1 if i % 2 == 0 else -1]:
                result = sample(options.build_dir / f"{name}.exe", png)
                runs[name].append(result)
                print(i+1, name, result, flush=True)
    medians = {name: {case: {k: statistics.median(run[case][k] for run in values)
                             for k in values[0][case]} for case in values[0]}
               for name, values in runs.items()}
    report = options.build_dir / "measurements.json"
    report.write_text(json.dumps(dict(runs=runs, medians=medians), indent=2), encoding="utf-8")
    print(json.dumps(medians, indent=2))


if __name__ == "__main__":
    main()
