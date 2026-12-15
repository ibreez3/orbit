use crate::db::Database;
use crate::models::{FileEntry, Server};
use crate::ssh;
use crate::transport;
use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use ssh2::Sftp;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tracing::{error, info};

pub const DEFAULT_MAX_TEXT_FILE_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RemoteTextDocument {
    pub path: String,
    pub content: String,
    pub sha256: String,
    pub size: u64,
    pub permissions: Option<u32>,
    pub mtime: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveRemoteTextRequest {
    pub path: String,
    pub content: String,
    pub expected_sha256: Option<String>,
    #[serde(default)]
    pub allow_in_place_fallback: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum SaveRemoteTextOutcome {
    Saved {
        sha256: String,
        size: u64,
        mtime: Option<u64>,
    },
    Conflict {
        remote_sha256: String,
        remote_size: u64,
        remote_mtime: Option<u64>,
    },
}

pub type ProgressCallback = Box<dyn Fn(u64, u64) + Send + Sync>;

pub struct SftpManager;

impl SftpManager {
    fn with_sftp<F, T>(
        pool: &transport::SessionPool,
        server: &Server,
        db: &Database,
        f: F,
    ) -> Result<T>
    where
        F: FnOnce(&Sftp) -> Result<T>,
    {
        let _lease = pool.acquire_scoped(server, db)?;
        let result = pool.with_session_mut(&server.id, |session| {
            let sftp = session.sftp()?;
            f(&sftp)
        });
        result
    }

    pub fn list_dir_full(
        pool: &transport::SessionPool,
        server: &Server,
        db: &Database,
        path: &str,
    ) -> Result<Vec<FileEntry>> {
        Self::with_sftp(pool, server, db, |sftp| {
            let mut entries = Vec::new();
            for (entry_path, stat) in sftp.readdir(std::path::Path::new(path))? {
                let name = entry_path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                if name == "." || name == ".." { continue; }
                let modified = stat.mtime.and_then(|time| chrono::DateTime::from_timestamp(time as i64, 0))
                    .map(|time| time.format("%Y-%m-%d %H:%M:%S").to_string()).unwrap_or_default();
                let entry_name = entry_path.to_string_lossy().into_owned();
                #[cfg(windows)]
                let entry_name = entry_name.replace('\\', "/");
                entries.push(FileEntry {
                    name, path: entry_name, is_dir: stat.is_dir(),
                    size: stat.size.unwrap_or(0), modified,
                    permissions: stat.perm.map(|mode| format!("{:03o}", mode & 0o777)).unwrap_or_default(),
                });
            }
            entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(a.name.cmp(&b.name)));
            Ok(entries)
        })
    }

    pub fn download_file(
        pool: &transport::SessionPool,
        server: &Server,
        db: &Database,
        remote_path: &str,
        local_path: &str,
        progress_cb: Option<&ProgressCallback>,
    ) -> Result<()> {
        let _ = pool;
        crate::sftp_transfer::transfer(db, server, &crate::sftp_transfer::TransferRequest {
            id: String::new(), server_id: server.id.clone(), local_path: local_path.to_string(), remote_path: remote_path.to_string(), upload: false, overwrite: false,
        }, &crate::sftp_transfer::TransferControl::default(), progress_cb)
    }

    pub fn upload_file(
        pool: &transport::SessionPool, server: &Server, db: &Database,
        local_path: &str, remote_path: &str, progress_cb: Option<&ProgressCallback>,
    ) -> Result<()> {
        let _ = pool;
        crate::sftp_transfer::transfer(db, server, &crate::sftp_transfer::TransferRequest {
            id: String::new(), server_id: server.id.clone(), local_path: local_path.to_string(), remote_path: remote_path.to_string(), upload: true, overwrite: false,
        }, &crate::sftp_transfer::TransferControl::default(), progress_cb)
    }

    pub fn mkdir(
        pool: &transport::SessionPool,
        server: &Server,
        db: &Database,
        path: &str,
    ) -> Result<()> {
        Self::with_sftp(pool, server, db, |sftp| {
            sftp.mkdir(std::path::Path::new(path), 0o755)?;
            Ok(())
        })
    }

    pub fn remove(
        pool: &transport::SessionPool,
        server: &Server,
        db: &Database,
        path: &str,
        is_dir: bool,
    ) -> Result<()> {
        let sftp_res = Self::with_sftp(pool, server, db, |sftp| {
            if is_dir {
                sftp.rmdir(std::path::Path::new(path))?;
            } else {
                sftp.unlink(std::path::Path::new(path))?;
            }
            Ok(())
        });
        if is_dir && sftp_res.is_err() {
            let trimmed = path.trim();
            if trimmed.is_empty() || trimmed == "/" {
                bail!("禁止删除根目录");
            }
            let escaped = shell_single_quote(trimmed);
            ssh::SshManager::exec_command_checked(
                pool,
                server,
                db,
                &format!("rm -rf {}", escaped),
                "删除目录",
            )?;
            return Ok(());
        }
        sftp_res
    }

    pub fn upload_directory_packed(
        db: &Database,
        server: &Server,
        local_dir: &str,
        remote_parent_dir: &str,
        progress_cb: Option<&ProgressCallback>,
    ) -> Result<()> {
        let local_path = Path::new(local_dir);
        if !local_path.is_dir() {
            bail!("本地路径不是目录: {}", local_dir);
        }
        let parent = local_path
            .parent()
            .ok_or_else(|| anyhow!("无法解析本地父目录"))?;
        let name = local_path
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| !n.is_empty())
            .ok_or_else(|| anyhow!("无法解析目录名称"))?;
        let total_bytes = compute_dir_size(local_path);

        let guard = transport::create_session(server, db)?;
        let mut channel = guard.session.channel_session()?;
        let remote_escaped = shell_single_quote(remote_parent_dir);
        channel.exec(&format!(
            "mkdir -p {0} && tar -xzf - -C {0}",
            remote_escaped
        ))?;

        let mut child = crate::background_command("tar")
            .arg("-czf")
            .arg("-")
            .arg("-C")
            .arg(parent)
            .arg(name)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| anyhow!("启动本地 tar 失败: {}", e))?;

        let mut stdout = child
            .stdout
            .take()
            .ok_or_else(|| anyhow!("无法读取 tar 输出流"))?;
        let mut buf = [0u8; 64 * 1024];
        let mut transferred = 0u64;
        loop {
            let n = stdout.read(&mut buf)?;
            if n == 0 {
                break;
            }
            channel.write_all(&buf[..n])?;
            transferred = transferred.saturating_add(n as u64);
            if let Some(cb) = progress_cb {
                cb(transferred, total_bytes.max(transferred));
            }
        }
        channel.send_eof()?;
        let mut remote_stderr = String::new();
        let _ = channel.stderr().read_to_string(&mut remote_stderr);
        channel.wait_eof()?;
        channel.close()?;
        channel.wait_close()?;
        let exit_status = channel.exit_status().unwrap_or(-1);

        let child_out = child.wait_with_output()?;
        if !child_out.status.success() {
            bail!(
                "本地打包失败: {}",
                String::from_utf8_lossy(&child_out.stderr).trim()
            );
        }
        if exit_status != 0 {
            bail!("远端解压失败 (exit {}): {}", exit_status, remote_stderr.trim());
        }
        if let Some(cb) = progress_cb {
            let final_total = total_bytes.max(transferred);
            cb(final_total, final_total);
        }
        Ok(())
    }

    pub fn download_directory_packed(
        db: &Database,
        server: &Server,
        remote_dir: &str,
        local_parent_dir: &str,
        progress_cb: Option<&ProgressCallback>,
    ) -> Result<()> {
        let (remote_parent, dir_name) = split_posix_parent_and_name(remote_dir)?;
        std::fs::create_dir_all(local_parent_dir)?;

        let guard = transport::create_session(server, db)?;
        let mut channel = guard.session.channel_session()?;
        channel.exec(&format!(
            "tar -czf - -C {} {}",
            shell_single_quote(&remote_parent),
            shell_single_quote(&dir_name)
        ))?;

        let mut child = crate::background_command("tar")
            .arg("-xzf")
            .arg("-")
            .arg("-C")
            .arg(local_parent_dir)
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| anyhow!("启动本地 tar 解压失败: {}", e))?;

        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| anyhow!("无法写入 tar 输入流"))?;
        let mut buf = [0u8; 64 * 1024];
        let mut transferred = 0u64;
        loop {
            let n = channel.read(&mut buf)?;
            if n == 0 {
                break;
            }
            stdin.write_all(&buf[..n])?;
            transferred = transferred.saturating_add(n as u64);
            if let Some(cb) = progress_cb {
                cb(transferred, 0);
            }
        }
        drop(stdin);
        let mut remote_stderr = String::new();
        let _ = channel.stderr().read_to_string(&mut remote_stderr);
        channel.wait_eof()?;
        channel.close()?;
        channel.wait_close()?;
        let exit_status = channel.exit_status().unwrap_or(-1);

        let child_out = child.wait_with_output()?;
        if exit_status != 0 {
            bail!("远端打包失败 (exit {}): {}", exit_status, remote_stderr.trim());
        }
        if !child_out.status.success() {
            bail!(
                "本地解压失败: {}",
                String::from_utf8_lossy(&child_out.stderr).trim()
            );
        }
        if let Some(cb) = progress_cb {
            cb(transferred, transferred);
        }
        Ok(())
    }

    pub fn read_text_tail(
        pool: &transport::SessionPool,
        server: &Server,
        db: &Database,
        path: &str,
        max_bytes: u64,
    ) -> Result<RemoteTextDocument> {
        let cap = if max_bytes == 0 { 256 * 1024 } else { max_bytes };
        Self::with_sftp(pool, server, db, |sftp| {
            let target = Path::new(path);
            let stat = sftp.stat(target)?;
            let total_size = stat.size.unwrap_or(0);
            let mut file = sftp.open(target)?;
            let offset = total_size.saturating_sub(cap);
            if offset > 0 {
                file.seek(SeekFrom::Start(offset))?;
            }
            let mut bytes = Vec::with_capacity(total_size.min(cap) as usize);
            file.read_to_end(&mut bytes)?;
            let mut slice = bytes.as_slice();
            if offset > 0 {
                if let Some(nl) = slice.iter().position(|&b| b == b'\n') {
                    slice = &slice[nl + 1..];
                }
            }
            let content = String::from_utf8_lossy(slice).into_owned();
            let sha256 = sha256_hex(slice);
            Ok(RemoteTextDocument {
                path: path.to_string(),
                content,
                sha256,
                size: total_size,
                permissions: stat.perm,
                mtime: stat.mtime,
            })
        })
    }

    pub fn read_text_document(
        pool: &transport::SessionPool,
        server: &Server,
        db: &Database,
        path: &str,
        max_size: u64,
    ) -> Result<RemoteTextDocument> {
        let limit = if max_size == 0 { DEFAULT_MAX_TEXT_FILE_BYTES } else { max_size };
        info!(target: "orbit::sftp", server = %server.name, path, max_size = limit, "read_text_document start");
        Self::with_sftp(pool, server, db, |sftp| {
            let (bytes, stat) = read_sftp_bytes_capped(sftp, Path::new(path), limit)?;
            let content = validate_utf8_text(&bytes)?;
            let sha256 = sha256_hex(&bytes);
            Ok(RemoteTextDocument {
                path: path.to_string(),
                content,
                sha256,
                size: bytes.len() as u64,
                permissions: stat.perm.map(|mode| mode & 0o777),
                mtime: stat.mtime,
            })
        })
    }

    pub fn save_text_document(
        pool: &transport::SessionPool,
        server: &Server,
        db: &Database,
        request: &SaveRemoteTextRequest,
    ) -> Result<SaveRemoteTextOutcome> {
        info!(target: "orbit::sftp", server = %server.name, path = %request.path, content_len = request.content.len(), "save_text_document start");
        let payload = request.content.as_bytes();
        let new_sha = sha256_hex(payload);

        Self::with_sftp(pool, server, db, |sftp| {
            let target = Path::new(&request.path);
            let existing = match sftp.stat(target) {
                Ok(stat) => Some(stat),
                Err(err) if err.code() == ssh2::ErrorCode::SFTP(2) => None,
                Err(err) => return Err(err.into()),
            };

            if let Some(ref stat) = existing {
                if !stat.is_file() {
                    bail!("目标路径不是普通文件，无法写入");
                }
                if let Some(ref expected) = request.expected_sha256 {
                    if stat.size.unwrap_or(0) > DEFAULT_MAX_TEXT_FILE_BYTES {
                        return Ok(SaveRemoteTextOutcome::Conflict {
                            remote_sha256: String::new(),
                            remote_size: stat.size.unwrap_or(0),
                            remote_mtime: stat.mtime,
                        });
                    }
                    let (current_bytes, current_stat) =
                        read_sftp_bytes_capped(sftp, target, DEFAULT_MAX_TEXT_FILE_BYTES)?;
                    let current_sha = sha256_hex(&current_bytes);
                    if current_sha != *expected {
                        return Ok(SaveRemoteTextOutcome::Conflict {
                            remote_sha256: current_sha,
                            remote_size: current_bytes.len() as u64,
                            remote_mtime: current_stat.mtime,
                        });
                    }
                }
            }

            let perm = existing
                .as_ref()
                .and_then(|s| s.perm)
                .map(|m| m & 0o777)
                .unwrap_or(0o644);
            let temp_path = remote_temp_path(&request.path)?;

            match sftp.open_mode(
                &temp_path,
                ssh2::OpenFlags::WRITE | ssh2::OpenFlags::CREATE | ssh2::OpenFlags::EXCLUSIVE,
                perm as i32,
                ssh2::OpenType::File,
            ) {
                Ok(mut tmp_file) => {
                    let write_res = (|| -> Result<()> {
                        tmp_file.write_all(payload)?;
                        tmp_file.flush()?;
                        tmp_file.setstat(ssh2::FileStat {
                            size: None,
                            uid: None,
                            gid: None,
                            perm: Some(perm),
                            atime: None,
                            mtime: None,
                        })?;
                        tmp_file.close()?;
                        let rename_res = sftp.rename(
                            &temp_path,
                            target,
                            Some(ssh2::RenameFlags::OVERWRITE | ssh2::RenameFlags::ATOMIC),
                        );
                        if rename_res.is_err() {
                            sftp.rename(&temp_path, target, Some(ssh2::RenameFlags::OVERWRITE))?;
                        }
                        Ok(())
                    })();
                    if write_res.is_err() {
                        let _ = sftp.unlink(&temp_path);
                    }
                    write_res?;
                }
                Err(tmp_err) => {
                    if !request.allow_in_place_fallback {
                        bail!("无法在同目录创建原子保存临时文件（可能目录只读）: {}", tmp_err);
                    }
                    let mut direct = sftp.open_mode(
                        target,
                        ssh2::OpenFlags::WRITE | ssh2::OpenFlags::CREATE | ssh2::OpenFlags::TRUNCATE,
                        perm as i32,
                        ssh2::OpenType::File,
                    )?;
                    direct.write_all(payload)?;
                    direct.flush()?;
                    direct.close()?;
                }
            }

            let updated_mtime = sftp.stat(target).ok().and_then(|s| s.mtime);
            Ok(SaveRemoteTextOutcome::Saved {
                sha256: new_sha,
                size: payload.len() as u64,
                mtime: updated_mtime,
            })
        })
    }

    pub fn read_text_file(
        pool: &transport::SessionPool,
        server: &Server,
        db: &Database,
        path: &str,
        max_size: u64,
    ) -> Result<String> {
        let doc = Self::read_text_document(pool, server, db, path, max_size)?;
        Ok(doc.content)
    }

    pub fn write_text_file(
        pool: &transport::SessionPool,
        server: &Server,
        db: &Database,
        path: &str,
        content: &str,
    ) -> Result<()> {
        let _ = Self::save_text_document(
            pool,
            server,
            db,
            &SaveRemoteTextRequest {
                path: path.to_string(),
                content: content.to_string(),
                expected_sha256: None,
                allow_in_place_fallback: true,
            },
        )?;
        Ok(())
    }

    pub fn rename(
        pool: &transport::SessionPool,
        server: &Server,
        db: &Database,
        old_path: &str,
        new_path: &str,
    ) -> Result<()> {
        info!(target: "orbit::sftp", server = %server.name, old_path, new_path, "🔵 rename 开始");
        let escaped_old = old_path.replace("'", "'\\''");
        let escaped_new = new_path.replace("'", "'\\''");
        let cmd = format!("mv '{}' '{}'", escaped_old, escaped_new);
        ssh::SshManager::exec_command(pool, server, db, &cmd)
            .map_err(|e| {
                error!(target: "orbit::sftp", server = %server.name, old_path, new_path, error = %e, "mv 重命名失败");
                e
            })?;
        info!(target: "orbit::sftp", server = %server.name, old_path, new_path, "✅ rename 完成");
        Ok(())
    }
}

fn shell_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn split_posix_parent_and_name(path: &str) -> Result<(String, String)> {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        bail!("不能打包根目录");
    }
    match trimmed.rsplit_once('/') {
        Some(("", name)) => Ok(("/".to_string(), name.to_string())),
        Some((parent, name)) if !name.is_empty() => Ok((parent.to_string(), name.to_string())),
        None => Ok((".".to_string(), trimmed.to_string())),
        _ => bail!("无效远端目录路径: {}", path),
    }
}

fn compute_dir_size(path: &Path) -> u64 {
    let mut total = 0u64;
    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten() {
            if let Ok(meta) = entry.metadata() {
                if meta.is_dir() {
                    total = total.saturating_add(compute_dir_size(&entry.path()));
                } else {
                    total = total.saturating_add(meta.len());
                }
            }
        }
    }
    total
}

fn read_sftp_bytes_capped(sftp: &Sftp, path: &Path, max_size: u64) -> Result<(Vec<u8>, ssh2::FileStat)> {
    let stat = sftp.stat(path)?;
    if !stat.is_file() {
        bail!("目标路径不是普通文件");
    }
    if let Some(size) = stat.size {
        if size > max_size {
            bail!("文件过大 ({} 字节)，超过限制 ({} 字节)", size, max_size);
        }
    }
    let mut file = sftp.open(path)?;
    let mut data = Vec::with_capacity(stat.size.unwrap_or(0).min(max_size) as usize);
    let mut chunk = [0u8; 32 * 1024];
    loop {
        let n = file.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        if (data.len() as u64) + (n as u64) > max_size {
            bail!("文件过大，读取超过限制 ({} 字节)", max_size);
        }
        data.extend_from_slice(&chunk[..n]);
    }
    Ok((data, stat))
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{:02x}", b);
    }
    out
}

pub fn validate_utf8_text(bytes: &[u8]) -> Result<String> {
    if bytes.contains(&0) {
        bail!("检测到二进制文件（包含 NUL 字节），不支持文本编辑");
    }
    std::str::from_utf8(bytes)
        .map(str::to_string)
        .map_err(|_| anyhow!("文件不是有效的 UTF-8 文本，无法以文本方式编辑"))
}

pub fn remote_temp_path(path: &str) -> Result<PathBuf> {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed.ends_with('/') {
        bail!("无效的远程文件路径");
    }
    let name = format!(".hostwren-tmp-{}", uuid::Uuid::new_v4().simple());
    if let Some(pos) = trimmed.rfind('/') {
        let parent = if pos == 0 { "/" } else { &trimmed[..pos] };
        let combined = if parent == "/" {
            format!("/{name}")
        } else {
            format!("{parent}/{name}")
        };
        Ok(PathBuf::from(combined))
    } else {
        Ok(PathBuf::from(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_utf8_and_rejects_binary_nul() {
        assert_eq!(validate_utf8_text(b"hello\nworld").unwrap(), "hello\nworld");
        assert!(validate_utf8_text(b"abc\0def").is_err());
        assert!(validate_utf8_text(&[0xff, 0xfe]).is_err());
    }

    #[test]
    fn computes_deterministic_sha256_and_same_dir_temp_path() {
        assert_eq!(
            sha256_hex(b"hello"),
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
        let tmp = remote_temp_path("/etc/nginx/nginx.conf").unwrap();
        let s = tmp.to_string_lossy();
        assert!(s.starts_with("/etc/nginx/.hostwren-tmp-"));
        let root_tmp = remote_temp_path("/hosts").unwrap();
        assert!(root_tmp.to_string_lossy().starts_with("/.hostwren-tmp-"));
    }

    #[test]
    fn serializes_save_outcome_tagged_json() {
        let conflict = SaveRemoteTextOutcome::Conflict {
            remote_sha256: "abc".into(),
            remote_size: 42,
            remote_mtime: Some(1700000000),
        };
        let v = serde_json::to_value(&conflict).unwrap();
        assert_eq!(v["status"], "conflict");
        assert_eq!(v["remote_sha256"], "abc");
    }

    #[test]
    fn splits_posix_directory_and_escapes_shell_quotes() {
        assert_eq!(
            split_posix_parent_and_name("/var/log/nginx/").unwrap(),
            ("/var/log".to_string(), "nginx".to_string())
        );
        assert_eq!(
            split_posix_parent_and_name("/opt").unwrap(),
            ("/".to_string(), "opt".to_string())
        );
        assert!(split_posix_parent_and_name("/").is_err());
        assert_eq!(shell_single_quote("a'b"), "'a'\\''b'");
    }
}
