# Windows 上的 GPUI 后端对比

## 2026-12-17 测试结果

LovelyPic 继续默认使用 GPUI 0.3.0。两个后端都通过了相同的界面测试。在这台机器上，Fast 的 24 次大图缩放耗时中位数多了 11.2%，24 次 HEX 滚动多了 9.9%。这两项在三轮中均由默认后端用时更短。Fast 在各场景结束时的工作集高出约 8–28 MiB，差距最大的是 HEX 滚动。

下表为每个后端各运行三轮的中位数。静置与 APNG 播放的时长由脚本指定，主要看 CPU 时间和工作集。APNG 的 CPU 时间在 GPUI 下为 125–172 ms，在 Fast 下为 109–203 ms，中位数只相差约一个计时单位，现有样本不足以判定谁更省 CPU。

| 场景 | GPUI 耗时 (ms) | Fast 耗时 (ms) | GPUI CPU (ms) | Fast CPU (ms) | GPUI 工作集 (MiB) | Fast 工作集 (MiB) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 静置 2 秒 | 2000.5 | 2000.5 | 15.6 | 15.6 | 261.2 | 269.1 |
| 大图缩放 24 次 | 1346.1 | 1497.0 | 1328.1 | 1484.4 | 268.6 | 280.7 |
| HEX 滚动 24 次 | 2040.5 | 2241.7 | 2000.0 | 2203.1 | 291.7 | 319.3 |
| APNG 播放 2 秒 | 2012.2 | 2015.4 | 171.9 | 156.3 | 87.8 | 101.5 |

结果只反映本机的隐藏窗口和这组操作。建议在切换发布后端前另测可见窗口的帧时间，并在不同显卡上复核。

## 复现方法

测试环境为 Windows 11 x64、Intel Core i5-13600KF、32 GB 内存、NVIDIA GeForce RTX 4060，Rust 1.100.0，GPUI Kit 1.0.0。默认后端是 GPUI 0.3.0，对照后端是 GPUI Fast 0.1.23。两个构建均启用工作台桥接和微信二维码引擎。桥接与主程序通过同一个 Kit 依赖选择后端。

在仓库根目录运行以下 PowerShell 命令。测试需要 Python 3.10 或以上版本，无需额外 Python 包。`ui-perf` 继承 Release 优化并启用调试断言，让 Kit Driver 能接收命令。日常发布构建继续使用 `--release`。

```powershell
cargo build --locked -p lovelypic --profile ui-perf --features ui-driver,workstation
Copy-Item -LiteralPath target/ui-perf/lovelypic.exe -Destination target/ui-perf/official.exe -Force
cargo build --locked -p lovelypic --profile ui-perf --features ui-driver,workstation,gpui/gpui-fast
Copy-Item -LiteralPath target/ui-perf/lovelypic.exe -Destination target/ui-perf/fast.exe -Force
python scripts/gpui_driver.py target/ui-perf/official.exe
python scripts/gpui_driver.py target/ui-perf/fast.exe
python scripts/gpui_benchmark.py --rounds 3
```

每轮用全新临时目录启动，性能测试窗口大小固定为 1440 × 810，按轮次交替两个后端的先后顺序。完整采样保存在 `target/ui-perf/measurements.json`。

- 静置和缩放使用同一张程序生成的 3072 × 2048 灰度 PNG，IDAT 按无压缩模式编码。静置时不发指令，采样 2 秒，缩放依次发送 12 次放大和 12 次缩小。
- HEX 在相同 IDAT 的开头连续向下滚动 24 次，每次 210 像素。结束时检查第 0 行已离开视口。
- APNG 使用内置的 `bouncing_apng` 样本，开始播放后预热 300 毫秒。隐藏窗口不会自行持续重绘，因此用 Driver 的 `wait 2000` 驱动重绘，测量包含这部分开销。计时结束后检查播放状态，间隔 110 毫秒抓取两帧并确认画面发生变化。

CPU 时间通过 Windows `GetProcessTimes` 获取，合计应用进程的用户态和内核态时间。工作集通过 `K32GetProcessMemoryInfo` 在各场景结束时读取。CPU 时间的采样粒度约为 15.6 毫秒，读数为零时也可能存在少量 CPU 活动。交互耗时包含 Driver 命令往返，单次结果受系统调度、窗口可见性和其他后台活动影响。此方法无法测量显示器实际帧率、尾帧延迟或显存峰值。
