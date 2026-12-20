# Fluxit roadmap

## Copy-only beta

Bounded concurrent Tokio file I/O; explicit file and directory queues edited before launch; independent destinations; same-process cooperative pause and resume; transient retries; content verification and no-clobber commit; verified rerun of finished files; JSON, CSV and HTML reports. The desktop supports queue files, conflict preview, cooperative Stop, exclusions and failed-item retries.

## Remaining product work

1. Qualify portable destination favorites and named exclusion presets in the Windows desktop. Keep path and metadata policies conservative.
2. Expand the existing desktop queue with prioritization, scheduling, bandwidth controls and ETA. Leave ordering fixed during an active run unless separately verified. Add recovery journal and byte-level resume only after interruption and source-change tests.
3. Add an opt-in Windows Explorer entry with easy removal and without replacing Explorer defaults. Add signed behavior tests in an isolated Windows 11 environment before suggesting production use; signing is not assumed available.
4. Qualify atomic replacement, safe move, ACLs and Windows alternate streams independently. Keep copy-only and refuse unsupported paths by default until those tests pass.
5. Benchmark portable Tokio first. Tokio's filesystem API offloads blocking filesystem operations; it is not asynchronous kernel disk submission. Measure large files, many small files, slow drives, contention, and mixed-size/Unicode sets with an equal integrity policy. Include wall time, throughput, CPU, memory, and destination integrity; distinguish warm/cold cache, verification time, recovery, and comparisons with Windows Robocopy, CopyFile2, and TeraCopy. Test NTFS and ReFS separately. No speed superiority has been measured.
6. Consider measured Windows overlapped/IOCP, sparse/file-clone paths, larger/adaptive buffers, and pipelining. Linux is a secondary target: retain a portable fallback and compare an optional io_uring backend. Do not enable registered buffers, SQPOLL, IOPOLL, CPU pinning or direct I/O by default without workload-specific evidence. Stage delta/block copy, compression, zero-copy, and SMB options behind separate eligibility and correctness checks.

References: [TeraCopy Pro feature list](https://support.codesector.com/en/articles/8789950-features-of-teracopy-pro), [Tokio filesystem documentation](https://docs.rs/tokio/latest/tokio/fs/), [Windows CopyFile2](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-copyfile2), [ReFS block cloning](https://learn.microsoft.com/en-us/windows-server/storage/refs/block-cloning).
