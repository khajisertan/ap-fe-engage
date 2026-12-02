"""Prepare a project-local libc-nnsdk ABI correction for Engage's audited SDK."""
import hashlib
import json
from pathlib import Path
import shutil

ROOT = Path(__file__).resolve().parents[1]
BASE = ROOT / '.tools/cargo/registry/src/index.crates.io-1949cf8c6b5b557f/libc-nnsdk-0.5.0'
DEST = ROOT / 'ap-runtime/vendor/libc-nnsdk'


def main():
    source = BASE / 'src/lib.rs'
    body = source.read_text(encoding='utf-8')
    edits = [
        ('pub type time_t = i32;', 'pub type time_t = i64; // Engage SDK timespec uses two 64-bit fields.'),
        ('pub type pthread_cond_t = *mut c_void;', '''// Engage 2.0.0 SDK initializer clears 32 bytes; cached pointer storage is too small.
#[repr(C)]
#[derive(Copy, Clone)]
pub struct pthread_cond_t {
    pub __storage: [u64; 4],
}'''),
        ('pub const PTHREAD_COND_INITIALIZER: pthread_cond_t = 0 as *mut _;',
         'pub const PTHREAD_COND_INITIALIZER: pthread_cond_t = pthread_cond_t { __storage: [0; 4] };'),
    ]
    for before, after in edits:
        if body.count(before) != 1:
            raise ValueError('Pinned libc-nnsdk source differs; inspect before porting')
        body = body.replace(before, after)
    output = body.encode('utf-8')
    target = DEST / 'src/lib.rs'
    sha = lambda b: hashlib.sha256(b).hexdigest()
    if target.exists() and sha(target.read_bytes()) not in {sha(source.read_bytes()), sha(output)}:
        raise ValueError('Unrecognized edits in isolated libc copy')
    if not DEST.exists():
        shutil.copytree(BASE, DEST, ignore=shutil.ignore_patterns('.cargo*'))
    target.write_bytes(output)
    report = dict(package='libc-nnsdk', version='0.5.0', source_sha256=sha(source.read_bytes()),
                  patched_sha256=sha(output), edits=edits,
                  scope='Engage SDK ABI: condvar 32 bytes align 8, timespec 64-bit seconds/nanoseconds',
                  runtime_qualification='pending; no shared registry or Rust-source edits')
    (ROOT / 'patches/aws-lc/libc-abi-patch.json').write_text(json.dumps(report, indent=2) + '\n', encoding='utf-8')
    print('Prepared vendored libc-nnsdk ABI correction; original cache unchanged.')


if __name__ == '__main__':
    main()
