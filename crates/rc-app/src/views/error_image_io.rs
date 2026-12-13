//! Preserve the exact input bytes. Annotations are normalized to the original
//! image dimensions and stored separately, so zooming never changes the data.
use egui::ColorImage;
use image::{ImageFormat, ImageReader, Limits};
use rc_core::Store;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

const IMAGE_LIMIT: u64 = 32 * 1024 * 1024;
const MARK_LIMIT: u64 = 2 * 1024 * 1024;
const MAX_MARKS: usize = 4096;
const FOLDER: &str = "artifacts/error-images";

#[derive(Clone)]
pub(super) struct Picture {
    pub pixels: ColorImage,
    pub marks: Vec<Mark>,
    pub name: String,
    original: Arc<[u8]>,
    filename: &'static str,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Mark {
    pub xyxy: [f32; 4],
    pub label: String,
}

impl Mark {
    fn valid(&self) -> bool {
        let [x1,y1,x2,y2] = self.xyxy;
        self.xyxy.iter().all(|n| (0.0..=1.0).contains(n))
            && x1 < x2 && y1 < y2
            && self.label.len() <= 512
    }
}

#[derive(Serialize, Deserialize)]
struct Annotations {
    name: String,
    marks: Vec<Mark>,
}

fn read_file(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let meta = path.symlink_metadata().map_err(|e| format!("无法读取文件，{e}"))?;
    if !meta.is_file() { return Err("请选择普通文件。".into()); }
    if meta.len() > limit { return Err(format!("文件太大，请选择不超过 {} MB 的文件。", limit >> 20)); }
    let mut data = Vec::new();
    fs::File::open(path).and_then(|f| f.take(limit + 1).read_to_end(&mut data))
        .map_err(|e| format!("无法打开文件，{e}"))?;
    if data.len() as u64 > limit { return Err("文件过大。".into()); }
    Ok(data)
}

pub(super) fn load_picture(path: &Path) -> Result<Picture, String> {
    let original: Arc<[u8]> = read_file(path, IMAGE_LIMIT)?.into();
    let (format, filename) = match image::guess_format(&original) {
        Ok(ImageFormat::Png) => (ImageFormat::Png, "image.png"),
        Ok(ImageFormat::Jpeg) => (ImageFormat::Jpeg, "image.jpg"),
        _ => return Err("请选择 PNG 或 JPEG 图片。".into()),
    };
    let reader = || {
        let mut limits = Limits::default();
        limits.max_image_width = Some(8192);
        limits.max_image_height = Some(8192);
        limits.max_alloc = Some(192 * 1024 * 1024);
        let mut r = ImageReader::with_format(Cursor::new(original.as_ref()), format);
        r.limits(limits);
        r
    };
    let (w,h) = reader().into_dimensions().map_err(|_| "无法读取图像尺寸，请检查图片是否完整。")?;
    if w == 0 || h == 0 || w > 8192 || h > 8192 || u64::from(w) * u64::from(h) > 16_777_216 {
        return Err("图片过大或尺寸无效。长边最多 8192 像素，总像素数最多 1677 万。".into());
    }
    let rgba = reader().decode().map_err(|_| "图片损坏或过大，无法显示。")?.into_rgba8();
    let pixels = ColorImage::from_rgba_unmultiplied([w as usize,h as usize], rgba.as_raw());
    let name = path.file_name().ok_or("图片缺少文件名。")?.to_string_lossy().into_owned();
    Ok(Picture { pixels, name, original, filename, marks: vec![] })
}

/// YOLO detection rows use class, centre x/y, width and height; exported
/// predictions can also include a confidence. Do not guess a class name.
pub(super) fn load_marks(path: &Path) -> Result<Vec<Mark>, String> {
    let text = String::from_utf8(read_file(path, MARK_LIMIT)?)
        .map_err(|_| "请选择 UTF-8 编码的 YOLO 标注文本。")?;
    let mut marks = Vec::new();
    for (line_no,line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let line = line.split('#').next().unwrap_or_default().trim();
        if line.is_empty() { continue; }
        if marks.len() >= MAX_MARKS { return Err("单张图最多导入 4096 个框。".into()); }
        let bad = || format!("第 {} 行标注无效。请用类别编号、中心横纵坐标、宽、高，坐标和尺寸按图片比例填写。", line_no + 1);
        let mut fields = line.split_whitespace();
        let class = fields.next().and_then(|s| s.parse::<u32>().ok()).ok_or_else(bad)?;
        let fraction = |s:&str| s.parse::<f32>().ok().filter(|n| (0.0..=1.0).contains(n));
        let mut next = || fields.next().and_then(fraction).ok_or_else(bad);
        let (x,y,w,h) = (next()?,next()?,next()?,next()?);
        let mut label = format!("类别 {class}");
        if let Some(conf) = fields.next() {
            let confidence = fraction(conf).ok_or_else(bad)?;
            if fields.next().is_some() { return Err(bad()); }
            label.push_str(&format!(" · 置信度 {:.1}%", 100.*confidence));
        }
        let xyxy = [x - w/2., y - h/2., x + w/2., y + h/2.];
        if xyxy.iter().any(|&n| !(-0.000001..=1.000001).contains(&n)) {
            return Err(bad());
        }
        let mark = Mark { xyxy: xyxy.map(|n| n.clamp(0.,1.)), label };
        if !mark.valid() { return Err(bad()); }
        marks.push(mark);
    }
    if marks.is_empty() { return Err("标注文件里没有检测框。可以直接在图上框选。".into()); }
    Ok(marks)
}

fn valid_id(id: &str) -> bool {
    id.starts_with("an_") && (4..=128).contains(&id.len())
        && id.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c,b'_'|b'-'))
}

/// The same allowlist is used to display project attachments and to back them up.
pub(crate) fn attachment_paths(reference: &str) -> Option<[String; 2]> {
    let (dir, name) = reference.rsplit_once('/')?;
    let id = dir.strip_prefix("artifacts/error-images/")?;
    if !valid_id(id) || !matches!(name, "image.png" | "image.jpg") { return None; }
    Some([reference.to_owned(), format!("{dir}/marks.json")])
}

fn image_root(store: &Store, create: bool) -> Result<PathBuf, String> {
    let mut path = store.root().canonicalize().map_err(|_| "项目目录不可用。")?;
    for part in Path::new(FOLDER).iter() {
        path.push(part);
        if create {
            match fs::create_dir(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(format!("无法创建图片目录，{e}")),
                _ => {}
            }
        }
        if !path.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return Err("项目的图片目录缺失或不是普通目录。".into());
        }
    }
    Ok(path)
}

pub(super) fn save_picture(store: &Store, anomaly_id: &str, pic: &Picture) -> Result<String,String> {
    if !valid_id(anomaly_id) { return Err("样本编号无效。".into()); }
    if pic.marks.len() > MAX_MARKS || !pic.marks.iter().all(Mark::valid) {
        return Err("有标注超出图片范围、尺寸为零或数量过多。请检查后保存。".into());
    }
    let data = serde_json::to_vec(&Annotations { name: pic.name.clone(), marks: pic.marks.clone() })
        .map_err(|e| e.to_string())?;
    if data.len() as u64 > MARK_LIMIT { return Err("标注文字过长，请精简后保存。".into()); }
    let dir = image_root(store,true)?.join(anomaly_id);
    fs::create_dir(&dir).map_err(|e| format!("无法新建样本图片目录，已有文件不会覆盖。{e}"))?;
    let write = |name: &str, bytes: &[u8]| -> std::io::Result<()> {
        let mut out = fs::OpenOptions::new().write(true).create_new(true).open(dir.join(name))?;
        out.write_all(bytes)?;
        out.sync_all()
    };
    if let Err(e) = write(pic.filename, &pic.original).and_then(|_| write("marks.json",&data)) {
        // Only the private folder just created for this one sample is touched.
        let _ = fs::remove_file(dir.join(pic.filename));
        let _ = fs::remove_file(dir.join("marks.json"));
        let _ = fs::remove_dir(&dir);
        return Err(format!("未能保存图片和标注，{e}"));
    }
    Ok(format!("{FOLDER}/{anomaly_id}/{}", pic.filename))
}

fn join_rel(base: &Path, rel: &str) -> PathBuf {
    let mut out = base.to_path_buf();
    for part in Path::new(rel).iter() {
        out.push(part);
    }
    out
}

pub(super) fn reopen_picture(store:&Store, reference:&str) -> Result<Picture,String> {
    let [image, labels] = attachment_paths(reference).ok_or("该记录没有项目内的错误图像。")?;
    let base = image_root(store,false)?;
    let dir = join_rel(store.root(), &image);
    let parent = dir.parent().ok_or("无效的样本目录。")?;
    if !parent.symlink_metadata().is_ok_and(|m| m.is_dir())
        || parent.canonicalize().map_err(|_| "样本目录缺失。")?.parent() != Some(base.as_path()) {
        return Err("样本目录缺失或不在项目内。".into());
    }
    let saved: Annotations = serde_json::from_slice(&read_file(&join_rel(store.root(), &labels), MARK_LIMIT)?)
        .map_err(|_| "标注文件无法读取。")?;
    if saved.marks.len() > MAX_MARKS || !saved.marks.iter().all(Mark::valid) {
        return Err("保存的检测框无效。".into());
    }
    let mut loaded = load_picture(&dir)?;
    loaded.name = Path::new(&saved.name).file_name().ok_or("图片名称无效。")?.to_string_lossy().into_owned();
    loaded.marks = saved.marks;
    Ok(loaded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image49_round_trip_keeps_original_bytes_and_annotations_without_overwriting() {
        let temp = tempfile::tempdir().unwrap();
        let (store,_) = Store::init_project(temp.path(),"图像").unwrap();
        let labels = temp.path().join("原图.txt");
        fs::write(&labels,"1 0.5 0.5 0.25 0.5\n2 0.5 0.5 1 1 0.85\n").unwrap();
        for ext in ["png","jpg"] {
            let source = temp.path().join(format!("原图.{ext}"));
            image::RgbImage::new(80,40).save(&source).unwrap();
            let mut pic = load_picture(&source).unwrap();
            pic.marks = load_marks(&labels).unwrap();
            assert_eq!(pic.marks[0].xyxy, [0.375,0.25,0.625,0.75]);
            let id = rc_core::new_id(rc_core::Kind::Anomaly);
            let reference = save_picture(&store,&id,&pic).unwrap();
            assert!(save_picture(&store,&id,&pic).is_err());
            assert_eq!(fs::read(&source).unwrap(),fs::read(store.root().join(&reference)).unwrap());
            fs::remove_file(source).unwrap();
            let loaded = reopen_picture(&store,&reference).unwrap();
            assert_eq!(loaded.name,pic.name);
            assert_eq!(loaded.pixels.resolution(),[80,40]);
            assert_eq!(loaded.marks,pic.marks);
        }
    }

    #[test]
    fn image49_invalid_labels_or_paths_are_not_accepted() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("bad.txt");
        for text in ["", "abc", "1 NaN 0.5 0.2 0.2","0 0.3 0.4 0 1", "1 0.1 0.4 0.5 0.2", "1 0 0 1 1 0.6 0.5"] {
            fs::write(&path,text).unwrap();
            assert!(load_marks(&path).is_err());
        }
        assert!(load_picture(&path).is_err());
        for path in ["/tmp/x.png","artifacts/error-images/../image.jpg","artifacts/error-images/an_1/other.png",
            "artifacts/error-images/an_evil/../../image.png"] {
            assert!(attachment_paths(path).is_none());
        }
    }
}
