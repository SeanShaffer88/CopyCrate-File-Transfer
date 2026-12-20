use super::*;
use std::{
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    sync::atomic::{AtomicBool, Ordering},
};

const NTFS: &[u16] = &[78, 84, 70, 83];

type Callback = unsafe extern "system" fn(
    i64,
    i64,
    i64,
    i64,
    u32,
    u32,
    isize,
    isize,
    *mut std::ffi::c_void,
) -> u32;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CopyFileExW(
        source: *const u16,
        target: *const u16,
        callback: Option<Callback>,
        context: *mut std::ffi::c_void,
        cancel: *mut i32,
        flags: u32,
    ) -> i32;
}

unsafe extern "system" fn cancel_after_partial(
    total: i64,
    copied: i64,
    _: i64,
    _: i64,
    _: u32,
    _: u32,
    _: isize,
    _: isize,
    context: *mut std::ffi::c_void,
) -> u32 {
    if copied > 0 && copied < total {
        // SAFETY: The synchronous caller owns this AtomicBool throughout the copy.
        unsafe { &*context.cast::<AtomicBool>() }.store(true, Ordering::Relaxed);
        1 // PROGRESS_CANCEL
    } else {
        0 // PROGRESS_CONTINUE
    }
}

fn native_copy(source: &Path, target: &Path, cancel: Option<&AtomicBool>) -> io::Result<()> {
    let wide = |p: &Path| {
        p.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    let (source, target) = (wide(source), wide(target));
    // SAFETY: Both NUL-terminated vectors and the optional context outlive this synchronous call.
    let success = unsafe {
        CopyFileExW(
            source.as_ptr(),
            target.as_ptr(),
            cancel.map(|_| cancel_after_partial as Callback),
            cancel.map_or(std::ptr::null_mut(), |flag| {
                std::ptr::from_ref(flag).cast_mut().cast()
            }),
            std::ptr::null_mut(),
            1, // COPY_FILE_FAIL_IF_EXISTS; buffered
        )
    };
    if success == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

async fn check_file(path: &Path) -> io::Result<()> {
    local_path(path).await?;
    let m = fs::symlink_metadata(path).await?;
    check_storage_profile(&m)?;
    if !ordinary(&m) || !m.is_file() || m.file_attributes() & !(0x20 | 0x80) != 0 {
        return Err(invalid(
            "native proof supports only archive/normal attributes",
        ));
    }
    check_streams(path).await
}

enum Fault {
    None,
    Corrupt,
    StageOccupied,
    FinalOccupied,
    Cancel,
}

async fn proof(fixture: &Path, fault: Fault) -> io::Result<()> {
    let input = fixture.join("fixture.bin");
    let parent = fixture.join("out");
    let final_path = parent.join("installed.bin");
    check_file(&input).await?;
    local_path(&parent).await?;
    check_storage_profile(&fs::symlink_metadata(&parent).await?)?;
    let volume = |dir: &Path| -> io::Result<Vec<u16>> {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(0x0200_0000)
            .open(dir)?;
        Ok(volume_from_handle(&file)?.0)
    };
    if volume(&input)? != NTFS || volume(&parent)? != NTFS {
        return Err(invalid("native proof requires NTFS"));
    }
    let source = fs::File::open(&input).await?;
    let initial = source.metadata().await?.modified()?;
    let events = (false, 0, 0, "native-proof");
    let expected = hash(&input, Control::default(), events).await?;
    let staging_dir = tempfile::Builder::new()
        .prefix(".copycrate-native-")
        .tempdir_in(&parent)?;
    let stage = staging_dir.path().join("candidate.part");
    if matches!(fault, Fault::StageOccupied) {
        fs::write(&stage, b"stage sentinel").await?;
        let result = native_copy(&input, &stage, None);
        assert_eq!(fs::read(&stage).await?, b"stage sentinel");
        return result;
    }
    if matches!(fault, Fault::Cancel) {
        let seen = AtomicBool::new(false);
        let result = native_copy(&input, &stage, Some(&seen));
        assert!(seen.load(Ordering::Relaxed));
        assert_eq!(result.as_ref().unwrap_err().raw_os_error(), Some(1235));
        assert!(!stage.exists(), "Win32 cancellation left a staged file");
        return result;
    }
    native_copy(&input, &stage, None)?;
    if matches!(fault, Fault::Corrupt) {
        fs::write(&stage, vec![0xEE; expected.0 as usize]).await?;
    }
    check_file(&stage).await?;
    check_file(&input).await?;
    let tmp = tempfile::TempPath::try_from_path(stage)?;
    if matches!(fault, Fault::FinalOccupied) {
        fs::write(&final_path, b"final sentinel").await?;
    }
    verify_and_commit(
        tmp,
        &Job {
            source: input,
            target: final_path,
            requested_target: None,
        },
        expected,
        Control::default(),
        (false, 0, 0),
        (&source, initial),
        None,
    )
    .await
}

async fn fixture() -> (tempfile::TempDir, Vec<u8>, std::time::SystemTime) {
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("fixture.bin");
    let output = tmp.path().join("out");
    std::fs::create_dir(output).unwrap();
    let data: Vec<u8> = (0..8 * 1024 * 1024).map(|i| (i % 251) as u8).collect();
    fs::write(&input, &data).await.unwrap();
    let initial = std::time::UNIX_EPOCH + Duration::new(1_712_345_678, 123_456_700);
    std::fs::OpenOptions::new()
        .write(true)
        .open(&input)
        .unwrap()
        .set_times(std::fs::FileTimes::new().set_modified(initial))
        .unwrap();
    (tmp, data, initial)
}

#[tokio::test]
async fn native_copy_proof_shares_byte_and_time_commit() {
    let (tmp, data, initial) = fixture().await;
    proof(tmp.path(), Fault::None).await.unwrap();
    let dest = tmp.path().join("out/installed.bin");
    assert_eq!(fs::read(&dest).await.unwrap(), data);
    assert_eq!(
        fs::metadata(&dest).await.unwrap().modified().unwrap(),
        initial
    );
    assert_eq!(
        std::fs::read_dir(dest.parent().unwrap()).unwrap().count(),
        1
    );
    assert_eq!(
        fs::read(tmp.path().join("fixture.bin")).await.unwrap(),
        data
    );
}

#[tokio::test]
async fn native_copy_proof_does_not_install_corrupt_cancelled_or_colliding_data() {
    for fault in [
        Fault::Corrupt,
        Fault::Cancel,
        Fault::StageOccupied,
        Fault::FinalOccupied,
    ] {
        let (tmp, data, _) = fixture().await;
        let out = tmp.path().join("out");
        let collision = matches!(fault, Fault::FinalOccupied);
        let kind = match fault {
            Fault::Corrupt => Some(io::ErrorKind::InvalidData),
            Fault::StageOccupied | Fault::FinalOccupied => Some(io::ErrorKind::AlreadyExists),
            _ => None,
        };
        let error = proof(tmp.path(), fault).await.unwrap_err();
        if let Some(kind) = kind {
            assert_eq!(error.kind(), kind);
        }
        assert_eq!(
            std::fs::read_dir(&out).unwrap().count(),
            usize::from(collision)
        );
        if collision {
            assert_eq!(
                fs::read(out.join("installed.bin")).await.unwrap(),
                b"final sentinel"
            );
        }
        assert_eq!(
            fs::read(tmp.path().join("fixture.bin")).await.unwrap(),
            data
        );
    }
}

#[tokio::test]
async fn native_copy_proof_refuses_real_ads_that_native_api_would_copy() {
    let (tmp, _, _) = fixture().await;
    let input = tmp.path().join("fixture.bin");
    let tag = input.with_extension("bin:proof-metadata");
    fs::write(tag, b"synthetic stream").await.unwrap();
    assert!(
        proof(tmp.path(), Fault::None)
            .await
            .unwrap_err()
            .to_string()
            .contains("named streams are not supported")
    );
    let out = tmp.path().join("out");
    assert_eq!(std::fs::read_dir(&out).unwrap().count(), 0);
    let unguarded = out.join("raw-demo.bin");
    native_copy(&input, &unguarded, None).unwrap();
    assert_eq!(
        fs::read(unguarded.with_extension("bin:proof-metadata"))
            .await
            .unwrap(),
        b"synthetic stream"
    );
}
