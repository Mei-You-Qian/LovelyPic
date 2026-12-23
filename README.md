<p align="center">
  <img src="crates/lovelypic/assets/logo.png" alt="LovelyPic" width="120" />
</p>

<h1 align="center">LovelyPic</h1>

<p align="center">
  在本地检查图片来源、复核 AI 生成线索、分析隐写和马赛克文字、识别二维码，或修复损坏的 PNG。<br />
  <em>A desktop toolkit for image forensics, steganography, pixelated text analysis, QR decoding and PNG repair.</em>
</p>

<p align="center">
  <a href="https://github.com/Tokeii0/LovelyPic/releases/latest"><img src="https://img.shields.io/github/v/release/Tokeii0/LovelyPic?style=flat-square&amp;color=f472b6" alt="Latest release" /></a>
  <img src="https://img.shields.io/badge/Windows-x64-0078d4?style=flat-square" alt="Windows x64" />
  <img src="https://img.shields.io/badge/Rust-GPUI-6366f1?style=flat-square" alt="Rust + GPUI" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-LovelyPic%20Custom-f59e0b?style=flat-square" alt="LovelyPic Custom License" /></a>
</p>

## 下载与升级

[最新版](https://github.com/Tokeii0/LovelyPic/releases/latest) · [v0.0.9 更新记录](https://github.com/Tokeii0/LovelyPic/releases/tag/v0.0.9) · [从源码构建](#从源码构建)

| Windows x64 · v0.0.9 | 使用方法 | 文件校验 |
| --- | --- | --- |
| [下载桌面版 EXE](https://github.com/Tokeii0/LovelyPic/releases/download/v0.0.9/LovelyPic-v0.0.9-windows-x64.exe) | 下载后直接运行。内置马赛克解析和增强扫码组件，首次使用 AI 检测时按需下载模型。 | [SHA-256](https://github.com/Tokeii0/LovelyPic/releases/download/v0.0.9/LovelyPic-v0.0.9-windows-x64.exe.sha256) |
| [下载命令行版 ZIP](https://github.com/Tokeii0/LovelyPic/releases/download/v0.0.9/LovelyPic-CLI-v0.0.9-windows-x64.zip) | 解压后运行 `lovelypic-cli.exe --help`，可用脚本批量处理图片。 | [SHA-256](https://github.com/Tokeii0/LovelyPic/releases/download/v0.0.9/LovelyPic-CLI-v0.0.9-windows-x64.zip.sha256) |

**从 LovelyPNG 升级**　项目自 v0.0.7 起更名为 LovelyPic。老用户可以在应用内检查更新，无需手动迁移设置、模型或校准记录。程序优先读取新目录中的数据，缺少某一项时会继续使用旧目录中的对应文件。

新安装的设置和模型保存在 `%APPDATA%\LovelyPic`，校准记录保存在 `%LOCALAPPDATA%\LovelyPic`。马赛克字形比对在本机完成。检查更新、下载模型和主动发送 AI 辅助请求时需要连接相应服务。

## 快速上手

**[马赛克解析](docs/mosaic-lens.md)** 已集成到 Windows 桌面版。按 `Ctrl+Shift+M` 在主窗口内切换，点击「返回工作区」回到编辑器。可选的 AI 辅助只在主动发送时将文字候选、误差和线索交给配置的服务。

打开原图后，按需要选择入口。支持 PNG、APNG、JPEG、WebP、BMP、GIF 和 TIFF。数据块编辑和结构修复适用于 PNG 系列文件。

| 想做什么 | 从这里开始 |
| --- | --- |
| 比对马赛克文字和文件名 | 点击「马赛克解析」，检查当前图片的选框，选择字符集后点「一键求解」。空白工作区会载入两行练习题。 |
| 识别普通码或艺术二维码 | 按 `Ctrl+5` 打开[二维码解析](#二维码解析)。普通码选「快速」，融入插画的二维码选「增强扫码」。 |
| 修补破损的二维码 | 在「二维码解析」中选[修补](#修补破损的二维码)，查看改动位置，将修补结果另存为 PNG。 |
| 查找隐藏的文字或文件 | 按 `Ctrl+5` 打开[隐写分析](#隐写分析)，点击「开始深度搜索」，按位置和提取方式查看结果。 |
| 判断图片是否由 AI 生成 | 打开「专家模式 → 真伪取证与溯源」，先看来源记录，再看[模型分数和分歧](#如何看-ai-检测结果)。 |
| 查看哪些区域影响了分数 | 在「AI 模型」中打开[分数影响图](#哪些区域影响了-ai-分数)，点击高亮区域对比模糊前后的分数。 |
| 整理多张图片的鉴定结果 | 使用[批量初筛和关系图](#ai-复核工具)，将结果合并导出为 Word，或为每张图片单独生成一份。 |
| 批量扫码、提取位平面或修复 PNG | 查看[命令行示例](#命令行工具)。 |

## 多格式隐写与二维码解析

打开图片后按 **Ctrl+5** 进入「深度分析」。在顶部切换「隐写分析」和「二维码解析」。也可以从「真伪取证与溯源」点击「隐写 / 二维码」。直接使用原文件即可，转存图片可能丢失附加数据或改变像素低位。

### 隐写分析

点击「开始深度搜索」。有结果时可查看来源位置、提取方法和预览，并按需复制文本或导出数据。也可在「位平面手动探索」切换通道及位序，用「自定义位掩码提取」复核。普通注释、缩略图和软件写入的扩展字段也可能被检出，需结合文件来源判断。

| 文件格式 | 原文件检查范围 |
| --- | --- |
| PNG / APNG | 原生位深、数据块、IDAT 余留、IEND 后数据及动画帧特征 |
| JPEG / JPG | F5 编码器特征与系数收缩、steghide 数据头、APP 标记段、COM 注释和 EOI 后数据 |
| WebP | RIFF 扩展块、对齐和容器尾部 |
| BMP | steghide 数据头、像素前间隙、逐行填充和文件尾 |
| GIF | 注释、应用扩展和结束标记后的数据 |
| TIFF | 经典 TIFF 的图像目录、文本和私有字段 |

**F5** 检查 JPEG 主图的编码器注释和标记段布局。样本充足时，还会读取原始量化 DCT 系数，将亮度网格横纵各平移 4 像素，按原量化表比较三个低频位置的系数分布。其他软件也可能使用同一编码器，重复压缩也会改变系数分布。「疑似 F5」需要进一步复核，分数仅供排序。

**steghide** 支持 JPEG 和未压缩的 1、4、8、24 位 BMP。默认检查空口令。如果知道原口令，可在「深度搜索」输入后重新搜索，提交后输入框会清空。检测会核对数据头魔数、版本、加密参数与长度，不解密或导出隐藏内容。口令不匹配或数据头受损时可能漏检。

命令行执行 `lovelypic-cli scan photo.jpg image.bmp` 即可检查。加上 `--steghide-stdin` 可从标准输入读取一行 UTF-8 口令，应用于这一批图片。查看 JSON 中的 `hidden_data.scanned` 和 `hidden_data.findings`。两种检测均在本地运行，无需安装 Java 或 steghide。

JPEG 系数检测支持常见的 8 位顺序和渐进式编码。主图超过 64 MiB、16,777,216 像素或系数缓冲区上限时，跳过系数检测，保留编码器特征检查。PNG 以外的位平面与 LSB 分析使用解码后的 8 位 RGBA。GIF、动画 WebP 和多页 TIFF 只分析当前导入的解码帧。JPEG 和有损 WebP 的像素低位可能已改变。

非 PNG 容器扫描最多检查 16 MiB 字段并显示 24 条容器线索，每条最多导出 4 MiB，合计最多 8 MiB。达到限制时只展示预览，避免导出截断数据。超出 16,777,216 像素时跳过完整像素缓冲区搜索，保留位平面扫描。

### 二维码解析

| 模式 | 适用场景 |
| --- | --- |
| 快速 | 使用 Rust 解码器 `quircs` 扫描可见二维码，支持多码、反色和镜像 |
| 增强扫码 | 小码、低对比度、光照不均或艺术二维码。OpenCV 微信扫码和 `quircs` 共同尝试反色、调整亮度、分离通道、局部二值化、模糊和缩放 |
| 位平面 | 透明度通道及 R、G、B、A 各通道最低 4 位中可见的二维码 |
| 修补 | 单个标准二维码的定位方块缺失、白边被裁掉或局部污损 |

使用前三种模式时，点击「解析二维码」。快速解析未读出内容时，可直接点击「改用增强扫码」。多码图片可逐项查看位置、裁剪预览和内容。可以复制文本或十六进制，或导出原始字节。程序不会自动访问二维码中的链接。APNG 请先暂停在目标帧。扫描工作图的长边最多 2048 像素，过小的二维码可裁切后复测。

「增强扫码」沿用 [LoveLy-QRCode-Scanner](https://github.com/Tokeii0/LoveLy-QRCode-Scanner) 的 [OpenCV WeChatQRCode](https://github.com/opencv/opencv_contrib/tree/4.13.0/modules/wechat_qrcode) 引擎，内置[微信检测和超分辨率模型](https://github.com/WeChatCV/opencv_3rdparty/tree/a8b69ccc738421293254aec5ddb38bd523503252)。检测模型定位二维码。小码首次解码失败时，OpenCV 可按需用超分辨率模型放大后重试。识别效果取决于原图保留的细节。

### 修补破损的二维码

1. 尽量将二维码摆正。图片中有多个码或背景杂乱时，先裁出要修补的单个二维码，保留完整边缘。
2. 按 **Ctrl+5**，选择「二维码解析 → 修补 → 修补二维码」。程序会补齐定位方块等固定图案，尝试用码内的纠错信息恢复数据，再生成带白边的黑白二维码。
3. 查看回读结果。点击「标出改动」可查看与采样网格相比发生变化的小格。蓝色表示补黑，橙色表示补白。「另存 PNG」和「在新标签打开」都使用无标记的黑白图，原图保持不变。

**已回读验证** 表示重新扫描生成的图片，读出的码字与纠错结果一致。若损坏超过纠错能力，界面会提示 **仅供预览**，候选图仍可能无法识别。原始数据已经丢失时，程序无法凭空还原内容。

- 对于融入插画纹理的艺术码，建议先用完整原图尝试「增强扫码」。常规扫描没有结果时，程序会自动缩小图片，再组合提亮或对比度调整、模糊和反色进行重试。结果卡片显示命中的处理方式，位置仍按原图像素标注。
- 结果卡片标注「微信 · OpenCV」、`quircs` 或「双引擎一致」。两个引擎在相同位置读出相同字节才合并，同一内容出现在不同位置会分别列出。只有 `quircs` 返回了版本号才会显示 QR 版本。
- Windows x64 发布版无需另装 Python 或 OpenCV。扫描时在临时目录展开内置程序和模型，通过本机管道处理灰度像素，不上传图片，也不把图片写入临时目录。停止或结束后清理临时文件。若微信进程无法启动或超时，面板会提示并继续用 `quircs` 扫描。

## 图像取证、编辑与修复

- **来源与编辑记录**　核对文件签名与扩展名，查看 EXIF、GPS、缩略图、XMP 编辑记录、IPTC 和编码特征。工作台会汇总时间线和互相矛盾的线索，可导出 HTML 或 JSON 报告。
- **内容凭证和生成标记**　离线检查 C2PA 声明和文件哈希，查找 AIGC、ComfyUI、Stable Diffusion、NovelAI 等生成标记。缺少标记的图片仍可能经过转存或编辑。
- **局部痕迹**　结合误差级别分析（ELA）、JPEG 块网格、复制粘贴区域、缩略图差异和模型热图复核可疑位置。YuNet 可定位人脸，供人脸模型与背景区域对照。
- **PNG 修复**　结合 IHDR 校验值与 IDAT 扫描行推算候选宽高，拖动画布边缘预览对齐效果。支持尝试恢复截断文件、校正数据块顺序和还原 Apple CgBI。建议将修复结果另存为新文件。
- **PNG 与 APNG 编辑**　拖动或临时禁用数据块，实时查看画布变化。还可编辑动画帧和调色板、无损压缩图片、清理隐私元数据。
- **图像对比**　同步缩放和平移两张图片，结合差异图、SSIM、pHash、dHash、PSNR 和颜色直方图检查细微变化。

### 布局与长内容操作

- 拖动左侧工具栏和画布之间的分隔线，松开后会保存宽度。打开图片后点击顶栏的「专业布局」，可以同时查看图片工具、画布、取证面板和底部的 HEX、扫描线、提取结果。拖动标签可以重新停靠，双击标签可放大或还原。下次启动会沿用布局，点击「重置布局」恢复默认排列。
- 拖选二维码内容、鉴定报告、元数据或提取结果中的文字，按 `Ctrl+C` 复制选区。`Ctrl+Shift+F` 在当前 PNG 的原始数据块中定位选区的 UTF-8 字节。经压缩、转码或推断出的内容可能没有原始匹配。连接取证工作台时，可选中 Flag 后按 `Ctrl+Shift+P` 推送匹配到的 Flag。
- 打开 tEXt、zTXt 或 iTXt 数据块后，可以直接编辑多行文本。`Ctrl+F` 支持全词查找，`Ctrl+Z` 和 `Ctrl+Y` 撤销、重做。JSON 支持高亮和折叠，「格式化 JSON」只调整字符串外的空白，点击保存才会写入数据块。
- HEX 和扫描线按可见范围渲染，支持滚动和直接跳转。HEX 偏移量支持十进制及 `0x` 前缀，扫描线行号从 0 开始。底部预览中点击偏移量或行号可打开相应的编辑器。面板变窄时，HEX 会自动减少每行字节数，保留完整的 ASCII 列。
- 输入 HEX 字节、偏移量、扫描线行号、图像尺寸、颜色和 APNG 参数时，格式或范围有误会在输入框旁提示。
- 批量鉴定可按原始顺序、文件名或模型分数排序，筛出有生成标记、模型分数至少 50% 或处理出错的文件。筛选方便逐项复核，导出的清单和关联图保留全部结果及原始编号。

## 如何看 AI 检测结果

先看总报告的来源记录，再看各模型的原始分数。模型训练目标不同，单个模型给出 99% 的分数并不意味着图片有 99% 的概率由 AI 生成。

- **全图判断**需要至少两个适用模型给出高分，且高分模型过半、加权分数达标。推荐组合用 Frontier 和 CommunityForensics 交叉检查全图，YuNet 定位人脸，Deepfake v2 复核人脸区域。已有旧组合时，点击「下载推荐组合」即可补齐缺少的模型。
- **局部提示**需要至少两个模型在同一张脸或同一图块上给出高分，且各自的背景分数较低。热图也会显示未经其他模型支持的峰值，方便人工核对。
- **无法判断**表示缺少足够证据。单模型高分、模型意见相左、截屏线索、相机信息或低色数图像都可能出现这一结果。截图可能含有生成内容，相机信息也可能随转存保留。文件中明确的生成标记仍会单独报告。

### AI 复核工具

打开图片，在「专家模式 → 真伪取证与溯源」进入完整工作台，点击「AI 复核工具」。第一次使用模型时，在「AI 模型」下载运行库和推荐组合。下载完成后可以离线分析。所有测试只处理副本。

分析完成后，可在「Word · 已分析标签」中选择「当前题」「全部合并」或「一题一份」导出 `.docx`。在「Word · 批量初筛」中也可合并或逐图导出。保存时请选择新文件名，已有文件会保留。

| 入口 | 用法 |
| --- | --- |
| 判定依据 | 阅读简明结论、支持与反向线索。点击「多模型复核」后对照各模型的整图原始分。 |
| 框选与截图 | 截图布局分析最多推荐三个嵌入图片的候选区域，点击可复测。也可拖出矩形或调整四角，对比整图和裁切后的分数。选区改变构图和采样，分差只能作为线索。 |
| 共识与重绘 → 多模型共识热图 | 选择至少两个通用模型，点击「开始扫描」。逐格模糊后，红色表示多个模型降分，橙色表示仅一个降分，蓝色表示方向分歧。点击格子查看各模型的变化。 |
| 共识与重绘 → 局部重绘复核 | 同一次扫描可切换两种视图。对比同一格及其 1.5 倍范围、所有格的中位数和整图，寻找多个模型共同提示的局部异常。 |
| 稳定性 | 对照原图、75% 缩放、JPEG 质量 80、水平翻转、轻微模糊和保留中心 90% 宽高的分数。视图数发生变化时，采样方式也会影响结果。 |
| 批量与关系 | 也可从首页打开「批量鉴定与图片关系」。选择多张图或文件夹，查看生成标记、截图线索和单模型筛查分。没有可用模型时仍能比对文件。 |
| 批量与关系 → 图片关系图 | 对比文件和解码帧的 SHA-256，以及 pHash、dHash 和颜色分布，查找重复、疑似缩放或重新编码的图片。可导出 JSON。 |
| 反馈与校准 | 标为「相机实拍」「非 AI 截图」「AI 生成」或「编辑 / 混合」，可更正或删除。启用本地阈值后，在「判定依据」查看辅助筛查结果。 |

**局部复核的边界**　共识扫描要求图片宽高都至少 128 像素。每个模型独立测 4 × 4 格。重绘提示要求本格至少 80 分、扩大范围至少 65 分、所有格的中位数不超过 35 分、全图低于 65 分。局部使用单视图，部分模型只查看区域中心。压缩、文字、裁切边缘也可能导致高分，热图无法直接证明重绘或确定编辑边界。

**批量检查的范围**　每次最多 1,024 张，单文件不超过 128 MiB，只读所选文件夹首层，动图只比较一个解码帧。每张图最多关联前面最相似的一张，连线无法确认原图、作者或传播顺序。导出的 JSON 包含文件名、指纹、筛查结果和关系，分享前请检查内容。

**本机校准**　样本按解码像素指纹去重，按内置模型、推理后端选项及多裁切设置分别统计。每组至少需要 5 张 AI 和 5 张非 AI 样本，编辑或混合图不参与计算。按类别留出约两成验证，误报和漏检都没有增加才可手动启用。少量样本的结果只能反映这组图片。更改相关样本后需要重新验证。本地阈值只影响辅助提示，不会改写取证报告或训练模型。Windows 默认记录在 `%LOCALAPPDATA%\LovelyPic\calibration-v1.json`，包含像素指纹、标签、模型分数和启用的阈值，不写入原图或文件路径。

### 哪些区域影响了 AI 分数？

进入「真伪取证 → AI 模型」，点击「哪些区域影响了 AI 分数？」。也可以打开完整取证工作台的「AI 分数影响图」。首次使用需要先下载 ONNX 运行库和至少一个模型。

程序会先给原图打分，再把图片副本分成最多 4 × 4 格。每次只模糊一格，使用同一模型、推理后端和裁切设置重新计算全图分数。整个过程最多需要 17 次全图推理，按需运行，可以中途停止。

- **橙色**表示模糊后分数下降。右侧列出降分最多的三个区域，点击缩略图可以定位。**蓝色**表示模糊后分数上升。显示变化不足 1 分的区域保持透明。
- 点击任意格子，对照局部细节和模糊后的样子。两边的分数都针对整张图片。点击「查看原图」隐藏标注，或切换模型比较同一区域。
- 当模型分数接近上限、多个区域共同影响分数，或模型没有使用某个边缘区域时，单格模糊可能几乎没有效果。模糊本身也会改变图片特征，不能凭高亮认定该处由 AI 生成。影响图只解释当前模型的反应，不参与多模型投票，不修改原图或报告。

### Windows x64 推理加速

进入「专家模式 → 真伪取证与溯源 → AI 模型 → 推理后端」。首次使用时先下载基础 ONNX 运行库和模型，再选择需要的 GPU 后端并点击下载。程序会记住选择。推理在本机完成，图片不会上传。

- **自动**为默认选项。Frontier、CommunityForensics 和自定义模型依次尝试已安装的 CUDA、DirectML 和 CPU。内置四个 INT8 模型默认走 CPU，避免频繁切换模型时的加载开销。YuNet 人脸定位始终走 CPU。
- **CUDA** 适合配备 CUDA 12 和 cuDNN 9 的 NVIDIA 设备。下载的 [ONNX Runtime CUDA 包](https://www.nuget.org/packages/Microsoft.ML.OnnxRuntime.Gpu.Windows/1.24.4) 约 164 MB，不含驱动、CUDA 或 cuDNN。
- **DirectML** 可用于支持 DirectX 12 的 NVIDIA、AMD 和 Intel 设备。[ONNX Runtime DirectML 包](https://www.nuget.org/packages/Microsoft.ML.OnnxRuntime.DirectML/1.24.4) 约 12 MB。连续用同一个 INT8 模型检测多张图时，可以试试该选项。
- **CPU** 使用原有的基础运行库，方便复核分数。不同后端可能产生轻微数值差异。

GPU 运行库下载后会校验 SHA-256，并存放在 `%APPDATA%\LovelyPic\models\providers\1.24.4`。模型名前的标签显示本次使用的后端。看到 `[GPU → CPU]` 表示 GPU 不可用或执行失败，本次已用 CPU 重试。

## 从源码构建

安装 [rustup](https://rustup.rs/) 和 Windows MSVC C++ 构建工具。在项目目录运行 Cargo 时，rustup 会按 [rust-toolchain.toml](rust-toolchain.toml) 选择 Rust 1.100.0。Windows x64 MSVC 默认启用 `wechat-qr`，请确保命令行能找到 CMake 3.20+ 和 Ninja。首次构建会下载校验过的 OpenCV 4.13.0、opencv_contrib 源码和四个微信模型文件，约 145 MiB。静态编译的扫码程序和模型缓存在 `target/wechat/runtime`，并嵌入最终的单个 EXE。

```powershell
git clone https://github.com/Tokeii0/LovelyPic.git
Set-Location LovelyPic

# 可选，下载并校验发布版使用的 MiSans Medium 字体
.\scripts\prepare-mosaic-font.ps1

# 构建并运行内置马赛克解析的桌面版
cargo run --locked -p lovelypic --release

# 运行全部单元测试
cargo test --locked --workspace

# 仅用 Rust 二维码解码器构建，跳过 OpenCV 下载和编译
cargo build --locked --release -p lovelypic --no-default-features
```

其他平台或关闭默认功能时，「增强扫码」保留多轮预处理和 `quircs` 扫描。「快速」和「位平面」不依赖微信模型。微信引擎与相关组件的许可说明在 `target/wechat/runtime/NOTICE.txt` 中。

### 桌面交互测试

安装 Python 3.10 或以上版本后，在项目根目录执行以下命令。脚本通过 GPUI Kit Driver 操作测试窗口，使用临时配置目录和生成的 PNG，不改动用户的图片和设置。测试覆盖 1440 × 810 和最小窗口 1120 × 630。常规构建不启用 Driver。

```powershell
cargo build --locked -p lovelypic --features ui-driver
python scripts/gpui_driver.py
```

可在 Windows 上测试马赛克解析的入口、求解、返回、结果保留及标签切换。默认比对内置示例，追加 `--image "题图.png"` 可改用本地图片。脚本只操作测试副本，解码后会删除副本，以验证解析使用的是当前标签页在内存中的像素。

```powershell
cargo build --locked --profile ui-perf -p lovelypic --features ui-driver
python scripts/gpui_mosaic.py
```

发布版默认使用 GPUI 0.3.0。与 GPUI Fast 的对比结果和复现步骤见 [Windows GPUI 测试记录](docs/gpui-performance.md)。

## 命令行工具

在解压后的目录打开 PowerShell，将示例文件名换成本地图片路径。如果从源码构建，请先在项目根目录运行 `cargo build --locked --release -p lovelypic-cli`，再进入 `target/release`。

```powershell
.\lovelypic-cli.exe --help
.\lovelypic-cli.exe decode --deep code.png
.\lovelypic-cli.exe qr-repair --out repaired.png damaged.png
.\lovelypic-cli.exe report --out report.docx a.jpg b.png
.\lovelypic-cli.exe ai --recommended --heatmap heat.png photo.jpg
.\lovelypic-cli.exe c2pa 1.mp4 3.jpg 5.png
```

`ai` 复用桌面端缓存的 ONNX 运行库、模型和 YuNet 人脸定位模型（也可用 `LOVELY_PIC_MODELS_DIR` 或 `--data-dir` 指定目录），在本地输出各模型分数、联合判定与融合后的真伪结论；`--heatmap` 将神经局部热图另存为新的 PNG。运行时未安装会在 JSON 中给出明确错误。

`c2pa` 检查 PNG、JPEG、WebP 和 MP4（ISO-BMFF `uuid` 盒）中的 C2PA 内容凭据，输出清单、哈希状态和 JSON 式伪造清单的载荷（签名者、instruction 文本、URL、IP）。`scan` 的 `authenticity` 中也会包含 `preferred_time`（生成时间优先取 XMP）和 `c2pa_extra_payloads`。

`decode` 使用 rxing 读取二维码、Data Matrix、Aztec、PDF417 和一维条码等，输出 JSON。`--deep` 会额外扫描颜色通道和位平面。遇到融入插画的艺术码，请在桌面端使用「增强扫码」调用 OpenCV 微信模型。

`qr-repair` 只写入新文件。JSON 中的 `verified` 表示是否通过回读验证，`version` 是二维码版本，`changed_modules` 是改动的格数。`verified` 为 `false` 时，输出仅为候选图，`codes` 为空。

## 用本地样图复核模型分数

在程序中缓存 ONNX 推理引擎和模型后，可以从项目根目录运行下面的可选测试对比同一模型在单独检测和联合复核中的全图分数。测试只读取本地文件，同时打印联合复核的结果。

```powershell
$env:LOVELY_TEST_IMAGES = 'D:\samples\photo.jpg;D:\samples\screenshot.png'
cargo test --locked --release -p lovelypic offline_fixture_comparison -- --ignored --nocapture
```

已安装 GPU 运行库时，沿用上面的 `LOVELY_TEST_IMAGES`，运行以下命令比较各后端。每个模型记录首轮用时、后续三次的中位数以及相对 CPU 的分数差，另测整组联合复核用时。测试结束前会中止测试专用的 GPU 子进程，验证 CPU 回退。

```powershell
cargo build --locked --release -p lovelypic
$env:LOVELY_TEST_APP = (Resolve-Path -LiteralPath 'target/release/lovelypic.exe').Path
cargo test --locked --release -p lovelypic offline_gpu_comparison -- --ignored --nocapture
```

可以用同一组图片验证影响图的基准分数与正常检测是否一致。设置 `LOVELY_TEST_APP` 后会使用自动后端，未设置时使用 CPU。

```powershell
cargo test --locked --release -p lovelypic offline_region_impact -- --ignored --nocapture
```

安装推荐组合后，使用相同环境变量和宽高均不小于 128 像素的图片，验证稳定性、共识热图与局部复核。批量样图测试另行运行。

```powershell
cargo test --locked --release -p lovelypic offline_review_suite -- --ignored --nocapture
cargo test --locked --release -p lovelypic offline_batch_scan -- --ignored --nocapture
```

## 工程结构

| Crate | 说明 |
| --- | --- |
| `crates/lovelypic-core` | PNG / APNG 解析与修复、图像取证、C2PA 校验、隐写分析、条码解码和报告生成 |
| `crates/lovelypic` | 基于 [GPUI Kit 1.0](https://github.com/longbridge/gpui-kit/releases/tag/v1.0.0)（GPUI 0.3.0）的桌面界面、交互画布、本地 ONNX 推理和 OpenCV 增强扫码 |
| `crates/lovelypic-cli` | 命令行图像分析、条码解码、PNG 修复与 Word 报告导出 |

---

## 许可证 / License

本项目采用自定义许可证 [LovelyPic Custom License](LICENSE) 发布（基于 MIT 条款，额外禁止 Anthropic 旗下任何人员及任何模型拉取、开发或修改本项目）。
