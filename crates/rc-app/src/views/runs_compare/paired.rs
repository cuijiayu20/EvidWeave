//! Inspect exact pairs for the paired-rank-v1 archive format. No file I/O in a frame.
use flate2::read::MultiGzDecoder;
use rc_core::{Comparison, Db};
use std::{
    collections::HashSet,
    io::Read,
    path::{Component, Path},
    sync::{Arc, OnceLock},
};

type Report = [Vec<String>; 3];
type Job = Arc<OnceLock<Result<Report, &'static str>>>;

#[derive(Debug, Hash)]
struct Source {
    manifest: String,
    digest: String,
    archives: Vec<(String, String)>,
    checkpoints: [String; 2],
    domain: String,
    group: String,
    count: u32,
    values: [u64; 2],
}

fn condition(raw: &str, key: &str) -> Option<String> {
    let (field, value) = raw.split_once("==")?;
    let text: String = serde_json::from_str(value.trim()).ok()?;
    (field.trim() == key && !text.is_empty()).then_some(text)
}

fn source(db: &Db, cmp: &Comparison) -> Option<Source> {
    let ([left], [right]) = (cmp.left.as_slice(), cmp.right.as_slice()) else { return None };
    let (a, x) = db.find_eval(left)?;
    let (b, y) = db.find_eval(right)?;
    let slice = db.slices.get(&x.slice_id)?;
    let dataset = db.datasets.get(&x.dataset_id)?;
    let (domain, group) = slice.rule.split_once(" and ")?;
    let domain = condition(domain, "domain")?;
    let group = condition(group, "group")?;
    if cmp.paired != Some(true) || cmp.unit != "percent"
        || cmp.overlap_count != Some(x.sample_count) || x.sample_count == 0
        || x.sample_count != y.sample_count || x.protocol != y.protocol
        || x.metric != format!("{group}_top_correct_pct") || x.metric != y.metric
        || x.eval_script_version != "paired-rank-v1" || x.eval_script_version != y.eval_script_version
        || x.slice_id != y.slice_id || x.slice_version != y.slice_version || slice.version != x.slice_version
        || slice.dataset_id != dataset.id || slice.dataset_version != dataset.version
        || dataset.hash.len() != 64 || dataset.path.is_empty()
        || [x, y].iter().any(|e| e.dataset_id != dataset.id || e.dataset_version != dataset.version || !e.value.is_finite())
        || [a, b].iter().any(|r| !r.finished || r.params["来源"].as_str() != Some(dataset.path.as_str()))
    {
        return None;
    }
    let archives: Vec<_> = a.artifacts.iter()
        .filter(|f| f.hash.len() == 64 && b.artifacts.contains(f))
        .map(|f| (f.path.clone(), f.hash.clone())).collect();
    if archives.is_empty() { return None; }
    Some(Source {
        manifest: dataset.path.clone(), digest: dataset.hash.clone(), archives,
        checkpoints: [a.params["checkpoint_sha256"].as_str()?.into(), b.params["checkpoint_sha256"].as_str()?.into()],
        domain, group, count: x.sample_count, values: [x.value.to_bits(), y.value.to_bits()],
    })
}

fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity((data.len() + 9 + 63) & !63);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        for (slot, delta) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(delta);
        }
    }
    let mut hex = String::with_capacity(64);
    for word in h {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{word:08x}");
    }
    hex
}

// Hash the very bytes used for parsing, even if the file changes during the check.
fn verified(root: &Path, rel: &str, digest: &str) -> Option<Vec<u8>> {
    if !Path::new(rel).components().all(|c| matches!(c, Component::Normal(_))) { return None; }
    let mut joined = root.to_path_buf();
    for c in Path::new(rel).components() {
        if let Component::Normal(seg) = c {
            joined.push(seg);
        }
    }
    let path = joined.canonicalize().ok()?;
    if !path.starts_with(root) || !path.is_file() { return None; }
    const MAX: u64 = 16 << 20;
    let mut data = Vec::new();
    std::fs::File::open(path).ok()?.take(MAX + 1).read_to_end(&mut data).ok()?;
    if data.len() as u64 > MAX { return None; }
    let actual = sha256_hex(&data);
    actual.eq_ignore_ascii_case(digest).then_some(data)
}

fn read(root: &Path, s: &Source) -> Result<Report, &'static str> {
    let root = root.canonicalize().map_err(|_| "找不到项目文件夹。")?;
    let bytes = verified(&root, &s.manifest, &s.digest).ok_or("无法核实原始清单，请检查归档位置和摘要。")?;
    let m: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| "无法读取原始清单。")?;
    let test = &m["tests"][&s.domain];
    let [a, b] = &s.checkpoints;
    let baseline = &m["verification"]["A"]["checkpoint_sha256"];
    let model = &m["profile"]["checkpoint_sha256"];
    let reverse = baseline == b.as_str() && model == a.as_str();
    if !(reverse || baseline == a.as_str() && model == b.as_str()) || a == b || a.len() != 64 || b.len() != 64
        || test["included"][&s.group].as_u64() != Some(u64::from(s.count))
    {
        return Err("模型或样本数与配对清单不一致。");
    }
    let mut matches = s.archives.iter().filter(|(_, hash)| test["checksum"] == hash.as_str());
    let Some((path, hash)) = matches.next() else {return Err("双方没有与此切片匹配的共同归档。")};
    if matches.next().is_some() { return Err("此切片对应多个归档，无法唯一定位。"); }
    let gzip = verified(&root, path, hash).ok_or("无法核实样本归档，文件可能缺失或已更新。")?;
    let mut csv = String::new();
    const MAX: u64 = 48 << 20;
    MultiGzDecoder::new(&gzip[..]).take(MAX + 1).read_to_string(&mut csv)
        .map_err(|_| "样本归档无法解压。")?;
    if csv.len() as u64 > MAX { return Err("样本归档过大，暂不展开。"); }
    recount(&csv,s,reverse).ok_or("无法核实逐行配对、样本数或正确率，未展示样本。")
}

fn category_name(value: &str) -> &str {
    match value {
        "aeroplane" => "飞机", "bicycle" => "自行车", "bird" => "鸟", "boat" => "船",
        "bottle" => "瓶子", "bus" => "公交车", "car" => "汽车", "cat" => "猫",
        "chair" => "椅子", "cow" => "牛", "diningtable" => "餐桌", "dog" => "狗",
        "horse" => "马", "motorbike" => "摩托车", "person" => "人", "pottedplant" => "盆栽",
        "sheep" => "羊", "sofa" => "沙发", "train" => "火车", "tvmonitor" => "显示器",
        _ => value,
    }
}

fn recount(csv: &str, s: &Source, reverse: bool) -> Option<Report> {
    // This format contains plain scalar cells. Reject unsupported quoting or
    // ambiguous prediction columns rather than guessing how to align a row.
    if csv.contains('"') { return None; }
    let mut lines = csv.lines();
    let fields: Vec<_> = lines.next()?.split(',').collect();
    if fields.iter().collect::<HashSet<_>>().len() != fields.len() {return None;}
    let col = |key: &str| fields.iter().position(|&v| v == key);
    let (domain,group,image,ann,gt) = (col("domain")?,col("group")?,col("image")?,col("annotation_id")?,col("gt_class")?);
    let mut before = col("baseline_top")?;
    let mut others = fields.iter().enumerate().filter(|(i,v)|*i!=before && v.ends_with("_top"));
    let mut after = others.next()?.0;
    if others.next().is_some(){return None;}
    if reverse {std::mem::swap(&mut before,&mut after);}
    let mut rows: Report = Default::default();
    let mut keys = HashSet::new();
    let mut correct = [0u32; 2];
    for line in lines {
        let cells:Vec<_> = line.split(',').collect();
        if cells.len()!=fields.len() || cells[domain]!=s.domain {return None;}
        if cells[group]!=s.group {continue;}
        let (img,tag,truth,l,r) = (cells[image],cells[ann],cells[gt],cells[before],cells[after]);
        if [img,tag,truth,l,r].iter().any(|v|v.trim().is_empty()) || !keys.insert((img,tag)) {return None;}
        correct[0] += u32::from(l==truth);
        correct[1] += u32::from(r==truth);
        let category=match (l==truth,r==truth){
            (false,true)=>0, (true,false)=>1, (false,false)=>2, (true,true)=>continue,
        };
        let (truth,l,r) = (category_name(truth),category_name(l),category_name(r));
        let detail = match category {
            0 => format!("原来认成{l}，现在正确识别为{truth}。"),
            1 => format!("原来正确识别为{truth}，现在误认成{r}。"),
            _ if l == r => format!("两次都把{truth}误认成{r}。"),
            _ => format!("实际是{truth}，以前认成{l}，现在认成{r}。"),
        };
        rows[category].push(format!("{detail}  图像 {img} · 标注 {tag}"));
    }
    if keys.len()!=s.count as usize || correct.into_iter().zip(s.values).any(|(n,v)|
        (100. * f64::from(n) / f64::from(s.count) - f64::from_bits(v)).abs() > 1e-7
    ){return None;}
    Some(rows)
}

pub(super) fn show(ui: &mut egui::Ui, db: &Db, cmp: &Comparison, root: &Path) {
    let Some(s) = source(db,cmp) else {return};
    let id = ui.make_persistent_id(("paired_samples",root,&cmp.id,&s));
    let job = ui.ctx().data(|d| d.get_temp::<Job>(id));
    let Some(job) = job else {
        if ui.small_button("看变化样本").clicked() {
            let task = Job::default();
            ui.ctx().data_mut(|d| d.insert_temp(id,task.clone()));
            let root = root.to_owned();
            let ctx=ui.ctx().clone();
            std::thread::spawn(move||{
                let _ = task.set(read(&root,&s));
                ctx.request_repaint();
            });
        }
        return;
    };
    if ui.small_button("收起变化样本").clicked() {
        ui.ctx().data_mut(|d|d.remove::<Job>(id));
        return;
    }
    match job.get() {
        None => {ui.weak("正在核对逐条预测与记录的正确率…");}
        Some(Err(message))=> {ui.weak(*message);}
        Some(Ok(rows)) => {
            ui.label(format!("{} 个配对目标　纠正 {}　退化 {}　仍错 {}",s.count,rows[0].len(),rows[1].len(),rows[2].len()));
            ui.push_id(id, |ui|{
                for (label,items) in ["纠正","退化","仍错"].into_iter().zip(rows) {
                    if items.is_empty() {continue;}
                    ui.collapsing(format!("{label} · {}",items.len()),|ui|{
                        egui::ScrollArea::vertical().max_height(205.).show(ui,|ui|{
                            for item in items {ui.label(item);}
                        });
                    });
                }
            });
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "Requires an explicitly selected local paired classification archive"]
    fn paired45_read_actual_archive() {
        let path = std::path::PathBuf::from(std::env::var_os("RC_PAIRED_PROJECT").unwrap());
        let (db, _) = rc_core::Store::new(&path).load().unwrap();
        let mut checked = 0;
        for cmp in db.comparisons.values() {
            if let Some(spec) = source(&db, cmp) {
                let rows = read(&path, &spec).unwrap();
                println!("{}  {} 个目标  纠正 {}  退化 {}  仍错 {}", cmp.title, spec.count, rows[0].len(), rows[1].len(), rows[2].len());
                checked += 1;
            }
        }
        assert!(checked > 0);
    }

    #[test]
    fn sha256_matches_nist_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn paired45_same_accuracy_can_hide_both_corrections_and_regressions() {
        let csv = "domain,group,image,annotation_id,gt_class,baseline_top,model_top\n\
            wet,novel,x,1,cat,dog,cat\n\
            wet,novel,x,2,dog,dog,cat\n\
            wet,novel,y,1,cat,dog,dog\n\
            wet,novel,z,1,dog,dog,dog\n\
            wet,base,z,2,boat,boat,boat\n";
        let mut spec = Source {
            manifest: String::new(),
            digest: String::new(),
            archives: vec![],
            checkpoints: Default::default(),
            domain: "wet".into(),
            group: "novel".into(),
            count: 4,
            values: [50f64.to_bits(); 2],
        };
        let rows = recount(csv, &spec, false).unwrap();
        assert_eq!(rows.each_ref().map(Vec::len), [1, 1, 1]);
        assert!(rows[0][0].contains("x · 标注 1"));
        assert!(recount(csv, &spec, true).unwrap()[0][0].contains("x · 标注 2"));
        assert!(recount(&csv.replace("x,2", "x,1"), &spec, false).is_none());
        assert!(recount(&csv.replace("gt_class", "missing"), &spec, false).is_none());
        assert!(recount(&csv.replace("model_top", "score"), &spec, false).is_none());
        spec.count = 5;
        assert!(recount(csv, &spec, false).is_none());
        spec.count = 4;
        spec.values[1] = 75f64.to_bits();
        assert!(recount(csv, &spec, false).is_none());
    }
}
