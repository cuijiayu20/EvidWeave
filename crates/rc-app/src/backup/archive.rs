//! A portable archive of the files owned by EvidWeave, not the surrounding code repositories.
use crate::views::reasoning::layout::{layout_source, validate_layout, PORTABLE_LAYOUT};
use flate2::{read::MultiGzDecoder, write::GzEncoder, Compression};
use rc_core::{Db, Kind, Level, Space, Store};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;
use tar::{Archive, Builder, Header};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const FORMAT: &[u8] = b"EvidWeave space backup v1\n";

#[derive(Debug, PartialEq)]
struct Source {
    file: PathBuf,
    size: u64,
    modified: SystemTime,
}

type Files = BTreeMap<PathBuf, Source>;

pub(super) fn checked_db(path: &Path) -> Result<Db> {
    let (db, issues) = Store::new(path).load()?;
    if let Some(error) = issues
        .iter()
        .chain(rc_core::validate::validate(&db).iter())
        .find(|i| i.level == Level::Error)
    {
        return Err(format!("{}：{error}", path.display()).into());
    }
    Ok(db)
}

fn relative_local(path: &Path) -> bool {
    let bad_sep = if cfg!(windows) {
        false
    } else {
        path.to_string_lossy().contains('\\')
    };
    path.components().next().is_some()
        && path.components().all(|c| matches!(c, Component::Normal(_)))
        && !bad_sep
}

fn relative_archive(path: &Path) -> bool {
    path.components().next().is_some()
        && path.components().all(|c| matches!(c, Component::Normal(_)))
        && !path.to_string_lossy().contains('\\')
}

fn join_rel(base: &Path, rel: &Path) -> PathBuf {
    let mut out = base.to_path_buf();
    for c in rel.components() {
        if let Component::Normal(seg) = c {
            out.push(seg);
        }
    }
    out
}

fn posix_tar_path(path: &Path) -> Result<String> {
    let mut parts = Vec::new();
    for c in path.components() {
        match c {
            Component::Normal(seg) => {
                let s = seg
                    .to_str()
                    .ok_or("备份文件路径须使用 UTF-8 编码")?;
                parts.push(s);
            }
            _ => return Err("备份路径必须为规范相对路径".into()),
        }
    }
    if parts.is_empty() {
        return Err("备份路径不能为空".into());
    }
    Ok(parts.join("/"))
}

struct StagingDir(Option<PathBuf>);
impl StagingDir {
    fn new_in(parent: &Path) -> Result<Self> {
        let dir = tempfile::Builder::new()
            .prefix(".evidweave-restore-")
            .tempdir_in(parent)?
            .keep();
        Ok(Self(Some(dir)))
    }
    fn path(&self) -> &Path {
        self.0.as_deref().expect("staging dir active")
    }
    fn disarm(&mut self) {
        self.0 = None;
    }
}
impl Drop for StagingDir {
    fn drop(&mut self) {
        if let Some(dir) = self.0.take() {
            let _ = rc_core::remove_dir_all_force(&dir);
        }
    }
}

fn add_file(files: &mut Files, at: &Path, file: &Path) -> Result<()> {
    let meta = file.symlink_metadata()?;
    if !meta.is_file() || !relative_local(at) {
        return Err(format!("备份项不是普通文件：{}", file.display()).into());
    }
    files.insert(
        at.to_owned(),
        Source {
            file: file.to_owned(),
            size: meta.len(),
            modified: meta.modified()?,
        },
    );
    Ok(())
}

fn optional_file(files: &mut Files, at: &Path, file: &Path) -> Result<()> {
    if file.try_exists()? {
        add_file(files, at, file)?;
    }
    Ok(())
}

fn collect_dir(files: &mut Files, at: &Path, dir: &Path, json_only: bool) -> Result<()> {
    if !dir.try_exists()? {
        return Ok(());
    }
    if !dir.symlink_metadata()?.is_dir() {
        return Err(format!("备份目录不是普通目录：{}", dir.display()).into());
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') || name == "__MACOSX" {
            continue;
        }
        let next = at.join(&name);
        let ty = entry.file_type()?;
        if ty.is_dir() {
            collect_dir(files, &next, &entry.path(), json_only)?;
        } else if ty.is_symlink() {
            return Err(format!(
                "托管数据含符号链接，无法制作独立备份：{}",
                entry.path().display()
            )
            .into());
        } else if ty.is_file()
            && (!json_only || entry.path().extension().is_some_and(|s| s == "json"))
        {
            add_file(files, &next, &entry.path())?;
        }
    }
    Ok(())
}

fn managed(files: &mut Files, base: &Path, prefix: &Path, project: bool) -> Result<()> {
    // Do not follow a symlink in the parent of a selected directory.
    for output in [
        "links",
        "materials",
        ".rc",
        if project { "entities" } else { "submissions" },
    ] {
        if base
            .join(output)
            .symlink_metadata()
            .is_ok_and(|m| m.is_symlink())
        {
            return Err(format!("托管目录使用了符号链接：{}", base.join(output).display()).into());
        }
    }
    optional_file(
        files,
        &join_rel(prefix, Path::new("links/links.jsonl")),
        &join_rel(base, Path::new("links/links.jsonl")),
    )?;
    for (dir, json_only) in [
        ("materials/snapshots", false),
        ("materials/manifests", true),
        ("submissions", true),
        (".rc/history", true),
    ] {
        collect_dir(
            files,
            &join_rel(prefix, Path::new(dir)),
            &join_rel(base, Path::new(dir)),
            json_only,
        )?;
    }
    if project {
        add_file(
            files,
            &prefix.join("project.json"),
            &base.join("project.json"),
        )?;
        optional_file(
            files,
            &prefix.join("WORKSPACE.md"),
            &base.join("WORKSPACE.md"),
        )?;
        collect_dir(
            files,
            &prefix.join("entities"),
            &base.join("entities"),
            true,
        )?;
    } else {
        for kind in Kind::ALL {
            if matches!(kind, Kind::Space | Kind::Project) {
                continue;
            }
            let dir = base.join(kind.dir());
            if !dir.try_exists()? {
                continue;
            }
            if !dir.symlink_metadata()?.is_dir() {
                return Err(format!("空间实体目录无效：{}", dir.display()).into());
            }
            // In particular, materials/*.json are entity records. Snapshots are handled above.
            for e in fs::read_dir(&dir)? {
                let e = e?;
                if e.path().extension().is_some_and(|s| s == "json")
                    && !e.file_name().to_string_lossy().starts_with('.')
                {
                    add_file(
                        files,
                        &prefix.join(kind.dir()).join(e.file_name()),
                        &e.path(),
                    )?;
                }
            }
        }
    }
    Ok(())
}

fn inventory(root: &Path) -> Result<(Space, Files)> {
    let mut space = checked_db(root)?.space.ok_or("所选目录不是研脉空间")?;
    let mut files = Files::new();
    managed(&mut files, root, Path::new(""), false)?;
    let mut ids = BTreeSet::new();
    for (i, member) in space.projects.iter_mut().enumerate() {
        let member_path = Path::new(&member.path);
        let folder = if member_path.is_absolute() {
            member_path.canonicalize()?
        } else {
            join_rel(root, member_path).canonicalize()?
        };
        let db = checked_db(&folder)?;
        if db.project.as_ref().map(|p| &p.id) != Some(&member.id) || !ids.insert(member.id.clone())
        {
            return Err(format!("空间登记的项目与文件夹不匹配：{}", folder.display()).into());
        }
        member.path = format!("projects/project-{:04}", i + 1);
        let prefix = Path::new(&member.path);
        managed(&mut files, &folder, prefix, true)?;
        if let Some(file) = layout_source(&crate::settings::data_dir(), &folder, &member.id)? {
            validate_layout(&file)?;
            add_file(&mut files, &join_rel(prefix, Path::new(PORTABLE_LAYOUT)), &file)?;
        }
        // Some importers keep the provenance manifest next to the referenced
        // validation curve. Only take that manifest and explicitly used files.
        let evidence = folder.join("evidence");
        if evidence.symlink_metadata().is_ok_and(|m| m.is_symlink()) {
            return Err("项目证据目录使用了符号链接".into());
        }
        optional_file(
            &mut files,
            &join_rel(prefix, Path::new("evidence/sources.json")),
            &evidence.join("sources.json"),
        )?;
        let images = db
            .anomalies
            .values()
            .filter_map(|a| crate::views::error_image_io::attachment_paths(&a.sample_ref))
            .flatten()
            .collect::<Vec<_>>();
        let referenced = db
            .runs
            .values()
            .flat_map(|run| {
                run.curves_ref
                    .iter()
                    .chain(run.artifacts.iter().map(|a| &a.path))
            })
            .chain(
                db.experiments
                    .values()
                    .flat_map(|experiment| experiment.figures.iter().map(|f| &f.path)),
            )
            .chain(db.inbox.values().flat_map(|item| item.attachments.iter()))
            .chain(db.project.iter().flat_map(|p|p.studio.assets()))
            .chain(images.iter());
        for reference in referenced {
            let path = Path::new(reference);
            let chart = path.extension().and_then(|v| v.to_str()).is_some_and(|e| {
                matches!(
                    e.to_ascii_lowercase().as_str(),
                    "json"
                        | "jsonl"
                        | "csv"
                        | "tsv"
                        | "png"
                        | "jpg"
                        | "jpeg"
                        | "webp"
                        | "svg"
                        | "pdf"
                )
            });
            let src = join_rel(&folder, path);
            if chart
                && relative_archive(path)
                && (path.starts_with("artifacts") || path.starts_with("evidence"))
                && src.try_exists()?
            {
                if src.canonicalize()? != src {
                    return Err(format!("项目图表使用符号链接：{reference}").into());
                }
                add_file(&mut files, &join_rel(prefix, path), &src)?;
            }
        }
    }
    Ok((space, files))
}

fn append(
    builder: &mut Builder<GzEncoder<File>>,
    name: &Path,
    size: u64,
    data: impl Read,
) -> Result<()> {
    let tar_name = posix_tar_path(name)?;
    let mut header = Header::new_gnu();
    header.set_size(size);
    header.set_mode(0o600);
    header.set_cksum();
    builder.append_data(&mut header, tar_name, data)?;
    Ok(())
}

pub(super) fn pack(root: &Path, output: &Path) -> Result<String> {
    let (space, files) = inventory(root)?;
    let space_bytes = serde_json::to_vec_pretty(&space)?;
    let mut builder = Builder::new(GzEncoder::new(File::create(output)?, Compression::fast()));
    append(
        &mut builder,
        Path::new("backup-format"),
        FORMAT.len() as u64,
        FORMAT,
    )?;
    append(
        &mut builder,
        Path::new("space.json"),
        space_bytes.len() as u64,
        space_bytes.as_slice(),
    )?;
    for (name, src) in &files {
        append(
            &mut builder,
            name,
            src.size,
            File::open(&src.file)?.take(src.size),
        )?;
    }
    builder.into_inner()?.finish()?.sync_all()?;
    if inventory(root)? != (space.clone(), files) {
        return Err("打包期间空间内容有变化，请重新备份。".into());
    }
    Ok(space.name)
}

fn check_restored(root: &Path) -> Result<()> {
    // Check membership before loading any child. Restored archives may only reference themselves.
    let manifest: Space = serde_json::from_reader(File::open(root.join("space.json"))?)?;
    let mut ids = BTreeSet::new();
    for member in &manifest.projects {
        let path = Path::new(&member.path);
        if !relative_archive(path) || !path.starts_with("projects") || !ids.insert(member.id.clone()) {
            return Err("备份的项目清单含无效路径或重复项目".into());
        }
        let proj_dir = join_rel(root, path);
        let layout = join_rel(&proj_dir, Path::new(PORTABLE_LAYOUT));
        if layout.try_exists()? {
            validate_layout(&layout)?;
        }
        let db = checked_db(&proj_dir)?;
        if db.project.as_ref().map(|v| &v.id) != Some(&member.id) {
            return Err("备份的项目 ID 与空间清单不符".into());
        }
    }
    if checked_db(root)?.space.is_none() {
        return Err("恢复目录中没有有效的空间".into());
    }
    Ok(())
}

pub(super) fn export_local(root: &Path, parent: &Path) -> Result<PathBuf> {
    // Never expose a partial backup in Finder/Explorer, or clobber an older copy.
    let temp = tempfile::NamedTempFile::new_in(parent)?;
    let space = pack(root, temp.path())?;
    let output = parent.join(super::dav::filename(&space));
    // Check the exact bytes written, including the gzip trailer, and load
    // every restored project before announcing success.
    drop(unpack(temp.path(), parent)?);
    temp.persist_noclobber(&output)?;
    Ok(output)
}

fn unpack(backup: &Path, parent: &Path) -> Result<StagingDir> {
    let staging = StagingDir::new_in(parent)?;
    let mut tar = Archive::new(MultiGzDecoder::new(File::open(backup)?));
    let mut count = 0;
    let mut total = 0_u64;
    for item in tar.entries()? {
        let mut item = item?;
        let path = item.path()?.into_owned();
        if !relative_archive(&path) || !item.header().entry_type().is_file()
            || path.components().any(|c| matches!(c,Component::Normal(n) if n.to_string_lossy().starts_with('.') && n!=".rc"))
            || path.components().any(|c| matches!(c,Component::Normal(n) if n==".rc")) && !path.ancestors().any(|d| d.ends_with(".rc/history")) {
            return Err("备份含无效或不支持的条目".into());
        }
        count += 1;
        total = total.checked_add(item.size()).ok_or("备份长度无效")?;
        if count > 1_000_000 || total > 128_u64 * 1024 * 1024 * 1024 {
            return Err("备份超过可恢复的大小上限（128 GiB 或一百万项）".into());
        }
        let is_snapshot = path.ancestors().any(|p| p.ends_with("materials/snapshots"));
        let target = join_rel(staging.path(), &path);
        fs::create_dir_all(target.parent().ok_or("缺少上级目录")?)?;
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&target)?;
        let expected = item.size();
        if io::copy(&mut item, &mut file)? != expected {
            return Err("备份内容不完整".into());
        }
        if is_snapshot {
            let mut permissions = file.metadata()?.permissions();
            permissions.set_readonly(true);
            file.set_permissions(permissions)?;
        }
    }
    // TAR ends before gzip's trailer. Read to EOF so checksum/truncation errors surface.
    io::copy(&mut tar.into_inner(), &mut io::sink())?;
    if fs::read(staging.path().join("backup-format"))? != FORMAT {
        return Err("所选文件不是可识别的研脉备份".into());
    }
    fs::remove_file(staging.path().join("backup-format"))?;
    check_restored(staging.path())?;
    Ok(staging)
}

pub(super) fn restore(backup: &Path, parent: &Path, stem: &str) -> Result<PathBuf> {
    let mut staging = unpack(backup, parent)?;
    #[cfg(windows)]
    {
        for _ in 0..32 {
            let id = rc_core::new_id(Kind::Space);
            let suffix = id.trim_start_matches("sp_");
            let destination = parent.join(format!("研脉恢复-{stem}-{suffix}"));
            if destination.symlink_metadata().is_ok() {
                continue;
            }
            match fs::rename(staging.path(), &destination) {
                Ok(()) => {
                    staging.disarm();
                    return Ok(destination);
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        }
        return Err("无法创建唯一的恢复目录".into());
    }
    #[cfg(not(windows))]
    {
        // Reserve a fresh directory atomically. Never rename over a pre-existing empty folder.
        let destination = tempfile::Builder::new()
            .prefix(&format!("研脉恢复-{stem}-"))
            .rand_bytes(6)
            .tempdir_in(parent)?;
        fs::rename(staging.path(), destination.path())?;
        staging.disarm();
        Ok(destination.keep())
    }
}
