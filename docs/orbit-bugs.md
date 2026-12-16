# Orbit verification log

| Area | Status | Evidence or next check |
| --- | --- | --- |
| 15. Repeated file and shell reads | Frontend regression passed | Ten consecutive approved reads stop further calls, including mixed PowerShell reads and oversized batches. A successful source write resets the streak. Verify against a live model after rebuilding. |
| Desktop retries | Partial | Windows switched to Light and back to Dark. Release 0.1.34 kept a warning after alternative verification. Replayed window-title, focus and crop retries in the patched frontend. A full live run of both directions is still needed on the newer build. |
| Approval clarity | Tested | Home-relative approval labels, Git arguments and search patterns are visible. The live test showed the target folder before access. |
| Project routing | Tested locally | The first request can omit unrelated controls. Identical file reads reuse the earlier observation until a command or other action invalidates it. |
| Discovery | Tested locally | Recursive searches skip common credential filenames. Result limits apply to matches. Custom model ports require manual configuration. |
| Relay scope | Open | Check that locating a relay target does not enumerate unrelated folders. |
| Relay busy detection | Open | Verify with a live pending reply as well as a completed reply. |
| Privacy | Limited scan | No matches for known local identifiers or common credential markers in the checked source snapshots. Repeat before publishing. |

This is a partial log reconstructed from available reports. No personal test data belongs here.
