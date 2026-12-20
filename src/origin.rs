use super::*;
use std::{
    ffi::OsString,
    io::{Read, Write},
    os::windows::fs::OpenOptionsExt,
};

const MAX_MARKER: usize = 64 * 1024;

pub(super) struct Snapshot {
    bytes: Vec<u8>,
    // Hold a read handle without write/delete sharing until the copy ends.
    _lock: std::fs::File,
}

fn origin_path(path: &Path) -> OsString {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier:$DATA");
    stream
}

fn read_bounded(file: &mut std::fs::File) -> io::Result<Vec<u8>> {
    let mut data = Vec::new();
    file.take(MAX_MARKER as u64 + 1).read_to_end(&mut data)?;
    if data.is_empty() || data.len() > MAX_MARKER {
        return Err(invalid("origin marker must contain 1 byte to 64 KiB"));
    }
    Ok(data)
}

fn is_marked_ntfs(name: &[u16], flags: u32) -> bool {
    const NTFS: &[u16] = &[78, 84, 70, 83];
    const FILE_NAMED_STREAMS: u32 = 0x0004_0000;
    name == NTFS && flags & FILE_NAMED_STREAMS != 0
}

fn require_ntfs(file: &std::fs::File) -> io::Result<()> {
    let (name, flags) = volume_from_handle(file)?;
    if !is_marked_ntfs(&name, flags) {
        return Err(invalid(
            "preserving a Windows origin marker requires NTFS with named streams",
        ));
    }
    Ok(())
}

fn snapshot_blocking(path: &Path) -> io::Result<Option<Snapshot>> {
    if inspect_streams(path)? == StreamProfile::Plain {
        return Ok(None);
    }
    const FILE_SHARE_READ: u32 = 1;
    let mut lock = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(origin_path(path))?;
    require_ntfs(&lock)?;
    let bytes = read_bounded(&mut lock)?;
    Ok(Some(Snapshot { bytes, _lock: lock }))
}

pub(super) async fn snapshot(path: &Path) -> io::Result<Option<Snapshot>> {
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || snapshot_blocking(&path))
        .await
        .map_err(io::Error::other)?
}

fn verify_marker(path: &Path, expected: &[u8]) -> io::Result<()> {
    if inspect_streams(path)? != StreamProfile::OriginMarker {
        return Err(invalid("Windows origin marker is missing"));
    }
    let mut stream = std::fs::File::open(origin_path(path))?;
    if read_bounded(&mut stream)? != expected {
        return Err(invalid("Windows origin marker did not match"));
    }
    Ok(())
}

pub(super) async fn stage_and_verify(
    source: &Path,
    target: &Path,
    snapshot: Snapshot,
) -> io::Result<Snapshot> {
    let (source, target) = (source.to_owned(), target.to_owned());
    tokio::task::spawn_blocking(move || {
        require_ntfs(&std::fs::File::open(&target)?)?;
        let mut stream = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(origin_path(&target))?;
        stream.write_all(&snapshot.bytes)?;
        stream.sync_all()?;
        drop(stream);
        verify_marker(&target, &snapshot.bytes)?;
        verify_marker(&source, &snapshot.bytes)?;
        Ok(snapshot)
    })
    .await
    .map_err(io::Error::other)?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_marker_verification_refuses_missing_and_same_size_changed_content() {
        let root = tempfile::tempdir().unwrap();
        let f = root.path().join("candidate");
        std::fs::write(&f, b"ordinary").unwrap();
        let marker = b"[ZoneTransfer]\r\nZoneId=3\r\n";
        assert!(verify_marker(&f, marker).is_err());
        std::fs::write(origin_path(&f), b"[ZoneTransfer]\r\nZoneId=2\r\n").unwrap();
        assert!(verify_marker(&f, marker).is_err());
        std::fs::write(origin_path(&f), marker).unwrap();
        verify_marker(&f, marker).unwrap();
        assert!(!is_marked_ntfs(
            &"exFAT".encode_utf16().collect::<Vec<_>>(),
            0x40000
        ));
        assert!(!is_marked_ntfs(
            &"NTFS".encode_utf16().collect::<Vec<_>>(),
            0
        ));
    }
}
