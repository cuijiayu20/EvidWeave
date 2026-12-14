//! Edit HKCU only. Keep the unexpanded value, its type and other entries intact.
use super::Result;
use std::ptr::{null, null_mut};
use windows_sys::core::w;
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
    System::Registry::*,
    UI::WindowsAndMessaging::*,
};

struct Environment(HKEY);
impl Drop for Environment {
    fn drop(&mut self) {
        unsafe {
            RegCloseKey(self.0);
        }
    }
}

fn check(code: u32) -> Result<()> {
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!(
            "无法访问用户 PATH。{}",
            std::io::Error::from_raw_os_error(code as i32)
        ))
    }
}

impl Environment {
    fn open(edit: bool) -> Result<Self> {
        let mut key = null_mut();
        let access = KEY_QUERY_VALUE | if edit { KEY_SET_VALUE } else { 0 };
        unsafe {
            check(RegOpenKeyExW(
                HKEY_CURRENT_USER,
                w!("Environment"),
                0,
                access,
                &mut key,
            ))?;
        }
        Ok(Self(key))
    }

    fn get(&self) -> Result<(String, u32)> {
        let mut buf = vec![0u16; 32768];
        let mut size = (buf.len() * 2) as u32;
        let mut kind = 0;
        let code = unsafe {
            RegQueryValueExW(
                self.0,
                w!("Path"),
                null(),
                &mut kind,
                buf.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if code == ERROR_FILE_NOT_FOUND {
            return Ok((String::new(), REG_EXPAND_SZ));
        }
        check(code)?;
        if !matches!(kind, REG_SZ | REG_EXPAND_SZ) || size % 2 != 0 {
            return Err("用户 PATH 格式异常，未修改。".into());
        }
        buf.truncate((size / 2) as usize);
        while buf.last() == Some(&0) {
            buf.pop();
        }
        if buf.contains(&0) {
            return Err("用户 PATH 包含无效字符，未修改。".into());
        }
        Ok((
            String::from_utf16(&buf).map_err(|_| "无法读取用户 PATH，未修改。")?,
            kind,
        ))
    }

    fn put(&self, value: &str, kind: u32) -> Result<()> {
        let data: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
        if data.len() > 32767 {
            return Err("用户 PATH 过长，未修改。".into());
        }
        unsafe {
            if value.is_empty() {
                check(RegDeleteValueW(self.0, w!("Path")))?;
            } else {
                check(RegSetValueExW(
                    self.0,
                    w!("Path"),
                    0,
                    kind,
                    data.as_ptr().cast(),
                    (data.len() * 2) as u32,
                ))?;
            }
            // Explorer will give the updated environment to new terminals.
            SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                0,
                w!("Environment") as isize,
                SMTO_ABORTIFHUNG,
                500,
                null_mut(),
            );
        }
        Ok(())
    }
}

fn same(entry: &str, dir: &str) -> bool {
    entry
        .trim()
        .trim_matches('"')
        .trim_end_matches(['\\', '/'])
        .replace('/', "\\")
        .eq_ignore_ascii_case(dir.trim_end_matches('\\'))
}
fn edited(path: &str, dir: &str, on: bool) -> String {
    if on {
        if path.split(';').any(|p| same(p, dir)) {
            path.to_string()
        } else if path.is_empty() {
            dir.to_string()
        } else {
            format!("{dir};{path}")
        }
    } else {
        let mut removed = false;
        path.split(';')
            .filter(|entry| {
                if !removed && same(entry, dir) {
                    removed = true;
                    false
                } else {
                    true
                }
            })
            .collect::<Vec<_>>()
            .join(";")
    }
}

pub(super) struct UserPath;
impl super::SearchPath for UserPath {
    fn contains(&self, dir: &str) -> Result<bool> {
        Ok(Environment::open(false)?
            .get()?
            .0
            .split(';')
            .any(|s| same(s, dir)))
    }
    fn change(&self, dir: &str, on: bool) -> Result<()> {
        if dir.contains([';', '"']) {
            return Err("安装路径包含 PATH 不支持的字符。".into());
        }
        let env = Environment::open(true)?;
        let (old, kind) = env.get()?;
        let new = edited(&old, dir, on);
        if old != new {
            if env.get()? != (old, kind) {
                return Err("PATH 刚被其他程序修改，请重试。".into());
            }
            env.put(&new, kind)?;
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn user_path_exact_entry_only() {
        let dir = r"C:\Users\测试 1\EvidWeave";
        let before = r"%LOCALAPPDATA%\Tools;;C:\Users\测试 1\EvidWeave2;";
        let after = edited(before, dir, true);
        assert_eq!(edited(&after, dir, true), after);
        assert_eq!(edited(&after, dir, false), before);
        let existing = r#""c:\Users\测试 1\EvidWeave\";D:\Tools"#;
        assert_eq!(edited(existing, dir, true), existing);
        assert_eq!(edited(existing, dir, false), r"D:\Tools");
    }
}
