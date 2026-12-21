use std::{
    ffi::OsString,
    fs::OpenOptions,
    io::{self, Read},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{
            FILE_DISPOSITION_INFO, FileDispositionInfo, MOVE_FILE_FLAGS, MoveFileExW,
            SetFileInformationByHandle,
        },
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, CoUninitialize, IPersistFile, IPersistStream,
        },
        UI::Shell::{
            FOLDERID_SendTo, IShellLinkW, KNOWN_FOLDER_FLAG, SHCreateMemStream,
            SHGetKnownFolderPath, ShellLink,
        },
    },
    core::{Interface, PCWSTR, w},
};

const LINK: &str = "Fluxit (review sources).lnk";
const ARG: &str = "--review-sources";
const MAX_LINK: u64 = 64 * 1024;

struct Com;
impl Com {
    fn start() -> io::Result<Self> {
        // S_FALSE is success too; each successful call must be balanced.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok() }.map_err(io::Error::other)?;
        Ok(Self)
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

fn wide(path: &Path) -> io::Result<Vec<u16>> {
    let mut v: Vec<_> = path.as_os_str().encode_wide().collect();
    if v.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Path contains a null character.",
        ));
    }
    v.push(0);
    Ok(v)
}

fn send_to() -> io::Result<PathBuf> {
    let buf = unsafe { SHGetKnownFolderPath(&FOLDERID_SendTo, KNOWN_FOLDER_FLAG(0), None) }
        .map_err(io::Error::other)?;
    // Windows owns a null-terminated allocation until CoTaskMemFree.
    let path = PathBuf::from(unsafe { OsString::from_wide(buf.as_wide()) });
    unsafe { CoTaskMemFree(Some(buf.0.cast())) };
    Ok(path)
}

fn shell_link() -> io::Result<IShellLinkW> {
    unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }.map_err(io::Error::other)
}

fn unprefixed(path: &Path) -> PathBuf {
    use std::path::{Component, Prefix};
    let mut parts = path.components();
    if let Some(Component::Prefix(p)) = parts.next()
        && let Prefix::VerbatimDisk(drive) = p.kind()
    {
        return PathBuf::from(format!("{}:\\", char::from(drive)))
            .join(parts.as_path().components().skip(1).collect::<PathBuf>());
    }
    path.to_owned()
}

fn install(folder: &Path, exe: &Path) -> io::Result<()> {
    let staging = tempfile::Builder::new()
        .prefix(".fluxit-shortcut-")
        .tempdir_in(folder)?;
    let stage = staging.path().join(LINK);
    let path = wide(exe)?;
    let working = wide(
        exe.parent()
            .ok_or_else(|| io::Error::other("Missing app folder."))?,
    )?;
    let from = wide(&stage)?;
    let to = wide(&folder.join(LINK))?;
    let link = shell_link()?;
    let persist: IPersistFile = link.cast().map_err(io::Error::other)?;
    unsafe {
        link.SetPath(PCWSTR(path.as_ptr()))
            .map_err(io::Error::other)?;
        link.SetWorkingDirectory(PCWSTR(working.as_ptr()))
            .map_err(io::Error::other)?;
        link.SetArguments(w!("--review-sources"))
            .map_err(io::Error::other)?;
        link.SetDescription(w!(
            "Review selected files in Fluxit. No transfer starts automatically."
        ))
        .map_err(io::Error::other)?;
        persist
            .Save(PCWSTR(from.as_ptr()), false)
            .map_err(io::Error::other)?;
        // Same directory volume and no replace flag. A competing name wins.
        MoveFileExW(
            PCWSTR(from.as_ptr()),
            PCWSTR(to.as_ptr()),
            MOVE_FILE_FLAGS(0),
        )
        .map_err(io::Error::other)?;
    }
    Ok(())
}

fn from_wide(buf: &[u16]) -> io::Result<OsString> {
    let end = buf
        .iter()
        .position(|&ch| ch == 0)
        .ok_or_else(|| io::Error::other("Shortcut field is too long."))?;
    Ok(OsString::from_wide(&buf[..end]))
}

fn remove(folder: &Path, exe: &Path) -> io::Result<bool> {
    let file = match OpenOptions::new()
        .access_mode(0x8000_0000 | 0x0001_0000) // GENERIC_READ | DELETE
        .share_mode(1) // FILE_SHARE_READ
        .custom_flags(0x0020_0000) // FILE_FLAG_OPEN_REPARSE_POINT
        .open(folder.join(LINK))
    {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.file_attributes() & 0x400 != 0 || metadata.len() > MAX_LINK {
        return Err(io::Error::other(
            "The existing Send To entry is not an ordinary shortcut.",
        ));
    }
    let mut bytes = Vec::new();
    (&file).take(MAX_LINK + 1).read_to_end(&mut bytes)?;
    let stream = unsafe { SHCreateMemStream(Some(&bytes)) }
        .ok_or_else(|| io::Error::other("Cannot read the shortcut."))?;
    let link = shell_link()?;
    let persist: IPersistStream = link.cast().map_err(io::Error::other)?;
    let mut existing_exe = vec![0u16; 32768];
    let mut arguments = [0u16; 256];
    unsafe {
        persist.Load(&stream).map_err(io::Error::other)?;
        // Read stored path without resolving or launching the shortcut.
        link.GetPath(&mut existing_exe, std::ptr::null_mut(), 4)
            .map_err(io::Error::other)?;
        link.GetArguments(&mut arguments)
            .map_err(io::Error::other)?;
    }
    let existing_exe = PathBuf::from(from_wide(&existing_exe)?);
    if unprefixed(&existing_exe) != unprefixed(exe) || from_wide(&arguments)? != ARG {
        return Err(io::Error::other(
            "The existing shortcut belongs to a different program or folder.",
        ));
    }
    let mark = FILE_DISPOSITION_INFO { DeleteFile: true };
    // Mark the very handle used for validation, not a name that could change.
    unsafe {
        SetFileInformationByHandle(
            HANDLE(file.as_raw_handle()),
            FileDispositionInfo,
            (&mark as *const FILE_DISPOSITION_INFO).cast(),
            std::mem::size_of_val(&mark) as u32,
        )
    }
    .map_err(io::Error::other)?;
    drop(file);
    Ok(true)
}

pub fn change(install_shortcut: bool) -> io::Result<&'static str> {
    let _com = Com::start()?;
    let folder = send_to()?;
    let exe = std::env::current_exe()?;
    if install_shortcut {
        install(&folder, &exe)?;
        Ok("Explorer shortcut added. Default Copy and Move are unchanged.")
    } else if remove(&folder, &exe)? {
        Ok("Explorer shortcut removed.")
    } else {
        Ok("No Explorer shortcut was present.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exclusive_install_and_owned_removal_use_only_scratch() {
        let _com = Com::start().unwrap();
        let root = tempfile::tempdir().unwrap();
        let owned = std::env::current_exe().unwrap();
        let other = owned.with_file_name("different-program.exe");
        assert!(!remove(root.path(), &owned).unwrap());
        install(root.path(), &owned).unwrap();
        let before = std::fs::read(root.path().join(LINK)).unwrap();
        assert!(!before.is_empty());
        assert!(install(root.path(), &other).is_err());
        assert!(remove(root.path(), &other).is_err());
        assert_eq!(std::fs::read(root.path().join(LINK)).unwrap(), before);
        assert!(remove(root.path(), &owned).unwrap());
        assert!(!root.path().join(LINK).exists());
    }
}
