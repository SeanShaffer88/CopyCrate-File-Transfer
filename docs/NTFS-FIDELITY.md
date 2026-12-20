# Windows file fidelity

These checks describe CopyCrate's current local Windows copy path. They do not certify backup, imaging, or synchronization.

| Case | Current treatment |
| --- | --- |
| Regular file data | Writes and flushes a temporary file beside the destination. Rereads both staging and source with BLAKE3. Commits without overwriting a name. |
| Last-write time of a new regular file going to NTFS | Reads the time from the opened source before streaming. After content verification it checks the source time again. It sets the time on the temporary file, flushes, closes, and reads it back exactly before commit. A failed readback or observed changed source time fails the transfer. |
| Existing target with matching data | Optional read-only verification. The target's data and last-write time stay unchanged. It is not a metadata comparison. |
| Existing different or locked target | No clobber. Conflict does not stop other eligible destinations. |
| Hard-linked source file | Accepts ordinary file data if it passes all other checks. The new destination is a separate file. Link identity and topology are not preserved. |
| Links, junctions or other reparse points | Refuses supported-path resolution at a reparse point instead of following it. |
| NTFS streams including Zone.Identifier | Refuses named streams. Contents are not copied or stripped. If the detected stream is a Windows origin marker, the report names it. A blocked file does not stop other eligible files. A source folder with a named stream stops the queue before any copy and reports the folder path. |
| Sparse, compressed, encrypted (EFS), offline or recall-on-data-access files | Refuses unsupported source storage attributes. Directory traversal refuses unsupported directory attributes before it reads nested entries. Destination directories and newly opened staging files also get storage-profile checks before copy. It does not decrypt EFS data or flatten sparse/compressed data. |
| Proven read-only CDFS source | Accepts normal streamless optical files by the existing volume-capability rule, not by ignoring a Windows error globally. |
| ACLs, ownership, creation/access time, directory timestamps, standard attributes and extended metadata | Not preserved or qualified. No ACL or privilege manipulation. New items use the destination's normal defaults. |
| Non-NTFS destination | No exact last-write preservation claim. A successful native volume query determines NTFS eligibility. |
| Power loss, simultaneous edits, hostile path replacement, network or other filesystems | Not guaranteed. Timestamp comparison is not a source snapshot or a proof that the source never changed during the transfer. Use stable trusted paths and quiescent sources. |

Native checks cover two exact 100 ns-aligned timestamps, existing verified metadata, an injected source-time change before staging metadata, a real sharing lock, real ADS, link identity, a directory junction, and real sparse/compressed attributes, including an empty compressed nested directory. No EFS keys, real encrypted files, network placeholders, or privileged configuration were used.

### Experimental Windows origin-marker preservation

Use `--preserve-origin-marker` on the CLI to copy a regular file with one
`Zone.Identifier` stream to a new file on NTFS. CopyCrate verifies the
main file data and reads the marker back from the staging file before
commit. It also checks the source marker again. It never removes or
interprets the marker. The BLAKE3 field in the normal report covers
main file data only.

This mode refuses extra streams, empty or oversized markers (over
64 KiB), named streams on directories, and any target that cannot keep
the marker. It does not overwrite or compare existing targets. Preview,
the desktop, and the normal CLI retain the default named-stream refusal.
