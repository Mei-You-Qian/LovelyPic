use crate::{demo, layout};
use arboard::Clipboard;
use gpui_kit::RenderImage;
use image::RgbImage;
use rfd::FileDialog;
use std::sync::Arc;
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const FONT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/builtin.ttf"));
const MAX_PIXELS: u64 = 18_000_000;

#[derive(Clone)]
pub struct Typeface {
    pub name: String,
    path: Option<PathBuf>,
}
impl Typeface {
    pub fn load(&self) -> Result<Vec<u8>, String> {
        let Some(p) = &self.path else {
            return Ok(FONT.to_owned());
        };
        if !p.is_file() || p.metadata().map_or(true, |m| m.len() > 85_000_000) {
            return Err("字体文件不存在或超过 85 MB".into());
        }
        let buf = fs::read(p).map_err(|_| "无法读取字体")?;
        ttf_parser::Face::parse(&buf, 0).map_err(|_| "不支持该字体文件")?;
        Ok(buf)
    }
}

pub(crate) fn check(w: u32, h: u32) -> Result<(), String> {
    if w < 4 || h < 4 || w.max(h) > 10000 || w as u64 * h as u64 > MAX_PIXELS {
        Err("请选择边长 4 至 10000 像素、总计不超过 1800 万像素的图片".into())
    } else {
        Ok(())
    }
}
fn flatten(mut im: image::RgbaImage) -> Result<RgbImage, String> {
    check(im.width(), im.height())?;
    for p in im.pixels_mut() {
        if p.0[3] < 255 {
            let a = p.0[3] as u32;
            for b in &mut p.0[..3] {
                *b = (255 - ((255 - *b as u32) * a + 127) / 255) as u8
            }
        }
    }
    Ok(image::DynamicImage::ImageRgba8(im).into_rgb8())
}
fn open_image(p: &Path) -> Result<RgbImage, String> {
    if !p.is_file() || p.metadata().map_or(true, |m| m.len() > 80_000_000) {
        return Err("请选择小于 80 MB 的图片".into());
    }
    let mut rd = image::ImageReader::open(p)
        .and_then(|r| r.with_guessed_format())
        .map_err(|_| "无法读取图片")?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(10000);
    limits.max_image_height = Some(10000);
    limits.max_alloc = Some(160 * 1024 * 1024);
    rd.limits(limits);
    let img = rd
        .decode()
        .map_err(|_| "图片损坏、尺寸过大或格式不支持。可用 PNG、JPG、WebP、BMP")?;
    check(img.width(), img.height())?;
    if img.color().has_alpha() {
        flatten(img.into_rgba8())
    } else {
        Ok(img.into_rgb8())
    }
}
fn clipboard_image() -> Result<RgbImage, String> {
    let mut clip = Clipboard::new().map_err(|_| "暂时无法访问剪贴板")?;
    let raw = clip
        .get_image()
        .map_err(|_| "剪贴板中没有位图，请先复制图片或截图")?;
    check(raw.width as u32, raw.height as u32)?;
    let rgba =
        image::RgbaImage::from_raw(raw.width as u32, raw.height as u32, raw.bytes.into_owned())
            .ok_or("剪贴板图像无效")?;
    flatten(rgba)
}
pub fn fonts() -> Vec<Typeface> {
    let mut fonts = vec![];
    if !FONT.is_empty() {
        fonts.push(Typeface {
            name: "MiSans Medium".into(),
            path: None,
        })
    }
    let sys = PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:/Windows".into()))
        .join("Fonts");
    for (name, file) in [
        ("微软雅黑", "msyh.ttc"),
        ("微软雅黑 粗体", "msyhbd.ttc"),
        ("宋体", "simsun.ttc"),
        ("黑体", "simhei.ttf"),
        ("Noto Sans SC Medium", "Noto Sans SC Medium (TrueType).otf"),
        ("Noto Sans SC", "Noto Sans SC (TrueType).otf"),
        ("Noto Sans SC Bold", "Noto Sans SC Bold (TrueType).otf"),
        ("等线 粗体", "Dengb.ttf"),
        ("楷体", "simkai.ttf"),
        ("等线", "Deng.ttf"),
        ("Arial", "arial.ttf"),
        ("Arial Bold", "arialbd.ttf"),
        ("Segoe UI", "segoeui.ttf"),
        ("Roboto", "Roboto-Regular.ttf"),
        ("Consolas", "consola.ttf"),
    ] {
        let path = sys.join(file);
        if path.is_file() {
            fonts.push(Typeface {
                name: name.into(),
                path: Some(path),
            })
        }
    }

    fonts
}
pub fn add_font() -> Result<Option<Typeface>, String> {
    let Some(p) = FileDialog::new()
        .set_title("选择用于字形匹配的字体")
        .add_filter("本地字体", &["ttf", "otf", "ttc"])
        .pick_file()
    else {
        return Ok(None);
    };
    let f = Typeface {
        name: p
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        path: Some(p),
    };
    f.load()?;
    Ok(Some(f))
}

pub struct Document {
    pub name: String,
    pub image: Arc<RgbImage>,
    pub preview: Arc<RenderImage>,
    pub layout: layout::Layout,
    pub example: bool,
}
pub enum Source {
    Host(String, image::RgbaImage),
    Path(PathBuf),
    Example,
    Paste,
}
pub fn pick() -> Option<Source> {
    FileDialog::new()
        .set_title("打开题图")
        .add_filter("图片", &["png", "jpg", "jpeg", "webp", "bmp"])
        .pick_file()
        .map(Source::Path)
}
pub fn read(source: Source) -> Result<Document, String> {
    let example = matches!(source, Source::Example);
    let (im, name) = match source {
        Source::Host(name, pixels) => (flatten(pixels)?, name),
        Source::Path(p) => (
            open_image(&p)?,
            p.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string(),
        ),
        Source::Example => {
            let f = fonts().first().ok_or("没有可用于生成示例的字体")?.load()?;
            (demo::example(&f)?, "示例题 · 两行字格".to_owned())
        }
        Source::Paste => (clipboard_image()?, "剪贴板截图".to_owned()),
    };
    let layout = layout::detect(&im);
    // GPUI takes uncompressed BGRA frames. Retain full RGB data for matching.
    let small = if im.width().max(im.height()) > 3820 {
        let k = 3820. / im.width().max(im.height()) as f32;
        Some(image::imageops::resize(
            &im,
            (k * im.width() as f32).ceil() as u32,
            (k * im.height() as f32).ceil() as u32,
            image::imageops::FilterType::Triangle,
        ))
    } else {
        None
    };
    let preview = preview(small.as_ref().unwrap_or(&im));
    Ok(Document {
        name,
        image: Arc::new(im),
        preview,
        layout,
        example,
    })
}

pub(crate) fn preview(src: &RgbImage) -> Arc<RenderImage> {
    let bgra = image::RgbaImage::from_fn(src.width(), src.height(), |x, y| {
        let [r, g, b] = src.get_pixel(x, y).0;
        image::Rgba([b, g, r, 255])
    });
    Arc::new(RenderImage::new(vec![image::Frame::new(bgra)]))
}
pub fn copy(text: String) -> Result<(), String> {
    Clipboard::new()
        .and_then(|mut c| c.set_text(text))
        .map_err(|_| "无法写入剪贴板".to_owned())
}
pub fn save(text: &str, filename: &str) -> Result<bool, String> {
    let Some(p) = FileDialog::new()
        .set_title("导出文本")
        .set_file_name(filename)
        .add_filter("文本文档", &["txt"])
        .save_file()
    else {
        return Ok(false);
    };
    if !p.extension().is_some_and(|s| s.eq_ignore_ascii_case("txt")) {
        return Err("请选择 .txt 文件".into());
    }
    fs::write(p, text.as_bytes()).map_err(|_| "保存失败，请检查文件夹权限")?;
    Ok(true)
}

pub struct MatchResult {
    pub report: crate::solver::Report,
    pub face: usize,
    pub compared: usize,
}

// Use one face for the entire selection. A digits-only font should not win
// by silently dropping the requested CJK candidates.
pub fn compare(
    im: &RgbImage,
    opts: &crate::solver::Options,
    fonts: &[(usize, Typeface)],
    stop: &std::sync::atomic::AtomicBool,
) -> Result<MatchResult, String> {
    let start = std::time::Instant::now();
    let mut reports = Vec::new();
    let mut last_error = String::from("请先添加字体");
    for (i, face) in fonts {
        if stop.load(std::sync::atomic::Ordering::Relaxed) {
            return Err("已停止匹配".into());
        }
        match face
            .load()
            .and_then(|bytes| crate::solver::solve(im, opts, &bytes, stop))
        {
            Ok(rep) => {
                let cost = rep
                    .cells
                    .iter()
                    .filter_map(|c| c.top.first())
                    .map(|c| c.error * c.error)
                    .sum::<f32>();
                reports.push((*i, rep, cost));
            }
            Err(e) => last_error = e,
        }
    }
    let coverage = reports
        .iter()
        .map(|(_, rep, _)| rep.tested)
        .max()
        .ok_or(last_error)?;
    reports.retain(|(_, rep, _)| rep.tested * 100 >= coverage * 95);
    let compared = reports.len();
    let (face, mut report, _) = reports
        .into_iter()
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .unwrap();
    report.ms = start.elapsed().as_millis();
    Ok(MatchResult {
        report,
        face,
        compared,
    })
}
