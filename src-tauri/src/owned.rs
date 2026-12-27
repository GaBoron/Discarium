//! Windows file identity and narrowly scoped cleanup for journaled files.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::{Path, PathBuf},
};
use uuid::Uuid;
use windows_sys::Win32::{Foundation::*, Storage::FileSystem::*};

pub fn identity(file: &File) -> Result<String> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // The handle stays open and info is writable for the duration of the call.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    ensure!(
        info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        "不支持重解析点"
    );
    Ok(format!(
        "{:08x}{:08x}{:08x}",
        info.dwVolumeSerialNumber, info.nFileIndexHigh, info.nFileIndexLow
    ))
}

pub fn change_time(file: &File) -> Result<i64> {
    let mut info = FILE_BASIC_INFO::default();
    // Unlike last-write time, the change time also reflects restored timestamps.
    if unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileBasicInfo,
            (&mut info as *mut FILE_BASIC_INFO).cast(),
            size_of_val(&info) as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error().into());
    }
    Ok(info.ChangeTime)
}

pub fn guard(path: &Path) -> Result<File> {
    Ok(OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?)
}

// Hold DELETE + READ without write or delete sharing so no other process can modify,
// delete, or rename this file while it is verified and published by handle.
pub fn lock_for_replace(path: &Path) -> Result<File> {
    OpenOptions::new()
        .access_mode(DELETE | FILE_GENERIC_READ)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|e| {
            if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32) {
                anyhow::anyhow!("替换失败，请关闭占用歌曲的程序后重试")
            } else {
                e.into()
            }
        })
}

pub fn rename_handle(file: &File, target: &Path, replace: bool) -> io::Result<()> {
    let abs = if target.is_absolute() {
        target.to_path_buf()
    } else {
        std::env::current_dir()?.join(target)
    };
    let wide: Vec<u16> = abs.as_os_str().encode_wide().collect();
    let header = std::mem::offset_of!(FILE_RENAME_INFO, FileName);
    let total = header + (wide.len() + 1) * size_of::<u16>();
    let mut buf = vec![0u64; total.div_ceil(size_of::<u64>())];
    unsafe {
        let info = buf.as_mut_ptr().cast::<FILE_RENAME_INFO>();
        (*info).Anonymous.ReplaceIfExists = replace;
        (*info).RootDirectory = std::ptr::null_mut();
        (*info).FileNameLength = (wide.len() * size_of::<u16>()) as u32;
        let dst = (buf.as_mut_ptr().cast::<u8>()).add(header).cast::<u16>();
        std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
        if SetFileInformationByHandle(
            file.as_raw_handle(),
            FileRenameInfo,
            buf.as_ptr().cast(),
            total as u32,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

pub fn digest(mut file: &File) -> Result<String> {
    let mut hash = Sha256::new();
    let mut buf = vec![0; 128 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(hash.finalize().iter().map(|v| format!("{v:02x}")).collect())
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Owned {
    pub path: PathBuf,
    pub id: String,
    pub hash: Option<String>,
}

impl Owned {
    pub fn verify(&self) -> Result<File> {
        let file = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&self.path)?;
        ensure!(
            identity(&file)? == self.id && self.hash.as_ref() == Some(&digest(&file)?),
            "备份校验失败"
        );
        Ok(file)
    }

    pub fn remove(&self) -> Result<()> {
        let token = self
            .path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix(".discarium-"))
            .context("临时文件名无效")?;
        Uuid::parse_str(token)?;

        let file = match OpenOptions::new()
            .access_mode(DELETE | FILE_GENERIC_READ)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&self.path)
        {
            // Only treat the file as confirmed absent when the parent directory is
            // reachable and Windows specifically reports ERROR_FILE_NOT_FOUND.
            // Offline volumes or unreachable parents return errors like
            // ERROR_PATH_NOT_FOUND and must keep the scratch record for later cleanup.
            Err(e)
                if e.raw_os_error() == Some(ERROR_FILE_NOT_FOUND as i32)
                    && self
                        .path
                        .parent()
                        .is_some_and(|dir| fs::metadata(dir).is_ok()) =>
            {
                return Ok(());
            }
            result => result?,
        };
        ensure!(identity(&file)? == self.id, "文件身份不符，已保留");
        if let Some(hash) = &self.hash {
            ensure!(&digest(&file)? == hash, "备份已变化，已保留");
        }
        // Delete through the same exclusively checked handle, never reopen by name.
        disposition(&file, true)
    }
}

// Mark empty files for OS cleanup until the durable ownership record exists.
pub fn create(path: &Path) -> Result<File> {
    let file = OpenOptions::new()
        .create_new(true)
        .access_mode(FILE_GENERIC_READ | FILE_GENERIC_WRITE | DELETE)
        .share_mode(0)
        .open(path)?;
    disposition(&file, true)?;
    Ok(file)
}

pub fn disposition(file: &File, delete: bool) -> Result<()> {
    let info = FILE_DISPOSITION_INFO { DeleteFile: delete };
    if unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            (&info as *const FILE_DISPOSITION_INFO).cast(),
            size_of_val(&info) as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}
