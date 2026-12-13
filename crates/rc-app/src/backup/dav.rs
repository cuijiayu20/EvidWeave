//! Only curl sees the credentials, via stdin. The URL is never allowed to contain them.
use percent_encoding::percent_decode_str;
use std::fs::{self, File};
use std::io::{BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use url::Url;
use xml::reader::{EventReader, XmlEvent};

#[derive(Clone)]
pub(super) struct Server {
    base: Url,
    user: String,
    password: String,
}
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const QUERY: &str = r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:"><d:prop><d:resourcetype/></d:prop></d:propfind>"#;

impl Server {
    pub fn new(address: &str, user: &str, password: &str) -> Result<Self> {
        let mut base = Url::parse(address.trim())
            .map_err(|_| "请输入完整的 WebDAV 目录地址，例如 https://nas.example/dav/backup/")?;
        if !matches!(base.scheme(), "https" | "http")
            || base.host().is_none()
            || !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
        {
            return Err("目录地址须为 HTTP(S)，账号与密码请填写在单独输入框。".into());
        }
        if base.scheme() == "http" {
            let local = match base.host() {
                Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
                Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
                Some(url::Host::Domain(host)) => host.eq_ignore_ascii_case("localhost"),
                None => false,
            };
            if !local {
                return Err("远程 WebDAV 地址请使用 HTTPS，本机回环地址可使用 HTTP。".into());
            }
        }
        if user.contains(':') || user.chars().chain(password.chars()).any(char::is_control) {
            return Err("账号或密码包含不支持的字符。".into());
        }
        if !base.path().ends_with('/') {
            base.path_segments_mut()
                .map_err(|_| "无效目录地址")?
                .push("");
        }
        Ok(Self {
            base,
            user: user.to_owned(),
            password: password.to_owned(),
        })
    }

    fn url(&self, name: &str) -> Url {
        let mut url = self.base.clone();
        if !name.is_empty() {
            url.path_segments_mut()
                .expect("validated HTTP URL")
                .pop_if_empty()
                .push(name);
        }
        url
    }

    fn request(
        &self,
        method: &str,
        name: &str,
        headers: &[String],
        upload: Option<&Path>,
        output: &Path,
    ) -> Result<()> {
        let mut cmd = if cfg!(target_os = "macos") {
            Command::new("/usr/bin/curl")
        } else if cfg!(target_os = "windows") {
            let sys = Path::new(r"C:\Windows\System32\curl.exe");
            Command::new(if sys.is_file() {
                sys.as_os_str()
            } else {
                std::ffi::OsStr::new("curl.exe")
            })
        } else {
            Command::new("curl")
        };
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        cmd.args([
            "--disable",
            "--silent",
            "--show-error",
            "--globoff",
            "--proto",
            "=http,https",
            "--connect-timeout",
            "12",
            "--max-time",
            "1800",
            "--speed-time",
            "60",
            "--speed-limit",
            "1",
            "--request",
            method,
            "--url",
            self.url(name).as_str(),
            "--output",
        ])
        .arg(output)
        .args(["--write-out", "%{http_code}", "--config", "-"]);
        if method == "PROPFIND" {
            cmd.args(["--max-filesize", "16777216"]);
        }
        for h in headers {
            cmd.arg("--header").arg(h);
        }
        if let Some(p) = upload {
            if method == "PROPFIND" {
                let mut file = std::ffi::OsString::from("@");
                file.push(p);
                cmd.arg("--data-binary").arg(file);
            } else {
                cmd.arg("--upload-file").arg(p);
            }
        }
        if !self.user.is_empty() {
            cmd.arg("--anyauth");
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("无法启动 WebDAV 连接程序：{e}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            if !self.user.is_empty() {
                let credential = format!("{}:{}", self.user, self.password)
                    .replace('\\', "\\\\")
                    .replace('"', "\\\"");
                writeln!(stdin, "user = \"{credential}\"")?;
            }
        }
        let result = child.wait_with_output()?;
        if !result.status.success() {
            let code = result.status.code().unwrap_or(0);
            let reason = match code {
                5 | 6 => "无法解析服务器地址，请检查网址与网络。",
                7 => "无法连接服务器，请检查地址、端口和网络。",
                28 => "与服务器的连接超时，请检查网络后重试。",
                35 | 51 | 60 | 77 => "服务器的安全连接或证书验证失败，请检查 HTTPS 地址与证书。",
                23 | 26 => "读取或写入本地备份文件失败，请检查磁盘空间与权限。",
                63 => "服务器返回的文件列表过大，请使用专门的备份目录。",
                _ => "与服务器通信失败，请检查网络后重试。",
            };
            return Err(format!("{reason}（连接错误 {code}）").into());
        }
        let code = String::from_utf8_lossy(&result.stdout)
            .trim()
            .parse::<u16>()
            .unwrap_or(0);
        if !(200..300).contains(&code) {
            let reason = match code {
                401 => "账号或密码不正确",
                403 => "账号对该目录没有所需权限",
                404 => "目录或备份不存在",
                405 => "服务器不支持此 WebDAV 操作，请检查目录地址",
                409 => "请先在服务器建立备份目录",
                412 => "同名备份已存在",
                423 => "服务器上的文件正在被锁定",
                507 => "服务器空间不足",
                300..=399 => "服务器返回了重定向，请填写最终 WebDAV 地址",
                _ => "服务器未完成请求",
            };
            return Err(format!("{reason}（HTTP {code}，{method}）").into());
        }
        Ok(())
    }

    pub fn list(&self) -> Result<Vec<String>> {
        let tmp = tempfile::tempdir()?;
        let query = tmp.path().join("query.xml");
        fs::write(&query, QUERY)?;
        let response = tmp.path().join("response.xml");
        self.request(
            "PROPFIND",
            "",
            &[
                "Depth: 1".into(),
                "Content-Type: application/xml; charset=utf-8".into(),
            ],
            Some(&query),
            &response,
        )?;
        let mut depth = Vec::new();
        let mut text = String::new();
        let mut names = Vec::new();
        let mut dav_root = false;
        for event in EventReader::new(BufReader::new(File::open(response)?)) {
            match event? {
                XmlEvent::StartElement { name, .. } => {
                    let dav = name.namespace.as_deref() == Some("DAV:");
                    if depth.is_empty() {
                        dav_root = dav && name.local_name == "multistatus";
                    }
                    depth.push(if dav { name.local_name } else { String::new() });
                    if depth == ["multistatus", "response", "href"] {
                        text.clear();
                    }
                }
                XmlEvent::Characters(s) | XmlEvent::CData(s)
                    if depth == ["multistatus", "response", "href"] =>
                {
                    text.push_str(&s)
                }
                XmlEvent::EndElement { .. } => {
                    if depth == ["multistatus", "response", "href"] {
                        if let Ok(url) = self.base.join(text.trim()) {
                            if let Some(segment) =
                                url.path_segments().and_then(|mut s| s.next_back())
                            {
                                let name = percent_decode_str(segment).decode_utf8_lossy();
                                let expected = self.url(&name);
                                if backup_name(&name)
                                    && url.origin() == self.base.origin()
                                    && percent_decode_str(url.path())
                                        .eq(percent_decode_str(expected.path()))
                                {
                                    names.push(name.into_owned());
                                }
                            }
                        }
                    }
                    depth.pop();
                }
                _ => {}
            }
        }
        if !dav_root {
            return Err("服务器未返回 WebDAV 文件列表，请检查地址是否为 WebDAV 目录。".into());
        }
        names.sort_unstable_by(|a, b| b.cmp(a));
        names.dedup();
        Ok(names)
    }

    pub fn upload(&self, name: &str, archive: &Path) -> Result<()> {
        if !backup_name(name) {
            return Err("无效的备份名称".into());
        }
        let tmp = format!("{name}.uploading");
        let response = tempfile::NamedTempFile::new()?;
        self.request(
            "PUT",
            &tmp,
            &[
                "Content-Type: application/gzip".into(),
                "If-None-Match: *".into(),
            ],
            Some(archive),
            response.path(),
        )?;
        let result = self.request(
            "MOVE",
            &tmp,
            &[
                format!("Destination: {}", self.url(name)),
                "Overwrite: F".into(),
            ],
            None,
            response.path(),
        );
        if result.is_err() {
            let _ = self.request("DELETE", &tmp, &[], None, response.path());
        }
        result
    }

    pub fn download(&self, name: &str, file: &Path) -> Result<()> {
        if !backup_name(name) {
            return Err("请选择有效的研脉备份。".into());
        }
        self.request("GET", name, &[], None, file)
    }
}

fn backup_name(s: &str) -> bool {
    s.starts_with("evidweave-")
        && s.ends_with(".tar.gz")
        && s.len() <= 250
        && !s.chars().any(|c| c.is_control() || matches!(c, '/' | '\\'))
}

pub(super) fn filename(space: &str) -> String {
    let stamp = rc_core::format_utc_filename_stamp(rc_core::now_ms());
    let label: String = space
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '-')
        .take(24)
        .collect();
    let id = rc_core::new_id(rc_core::Kind::Material);
    format!(
        "evidweave-{stamp}-{label}-{}.tar.gz",
        id.trim_start_matches("mat_")
    )
}

pub(super) fn display_name(name: &str) -> String {
    let file = name
        .trim_start_matches("evidweave-")
        .trim_end_matches(".tar.gz");
    let Some((timestamp, rest)) = file.split_once("Z-") else {
        return file.to_owned();
    };
    let Some((date, time)) = timestamp.split_once('_') else {
        return file.to_owned();
    };
    let Some((space, _)) = rest.rsplit_once('-') else {
        return file.to_owned();
    };
    let title = if space.is_empty() {
        "空间备份"
    } else {
        space
    };
    format!("{title}  ·  {date} {}（世界时）", time.replace('-', ":"))
}
