#!/usr/bin/env python3
"""Verify proposal bundle; explicit --write-proposal-manifest is NOT a normal gate."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import sys
sys.dont_write_bytecode = True

BASE = dict(bundle='exhaust-source', contract_version='0.1.0-rc1', proposal=2,
            status='pending_cross_project_review')
MAX_FILE = 8*1024*1024
MAX_FILES = 200
MAX_ENTRIES = 400
MAX_TOTAL = 32*1024*1024
RESERVED = {"con", "prn", "aux", "nul", *["com"+str(i) for i in range(1,10)], *["lpt"+str(i) for i in range(1,10)]}

def canonical(data):
    return (json.dumps(data, sort_keys=True, separators=(',', ':'), ensure_ascii=True)+'\n').encode('ascii')

def unique(pairs):
    data = {}
    for key, value in pairs:
        if key in data: raise ValueError('Duplicate JSON key')
        data[key] = value
    return data

def safe_name(name):
    if not isinstance(name,str) or not re.fullmatch(r'[A-Za-z0-9_./-]+',name):
        return False
    parts=name.split('/')
    return (all(p not in {'', '.', '..'} and p.lower() != '.git' and
                not p.endswith('.') and p.split('.')[0].lower() not in RESERVED
                for p in parts) and name.lower() != 'manifest.json')

def inventory(root):
    root=Path(root)
    pending=[root]
    seen=set()
    candidates=[]
    entries=0
    total=0
    # Bound discovery BEFORE hashing any content; never materialise an unbounded walk.
    while pending:
        directory=pending.pop()
        with os.scandir(directory) as listing:
            for entry in listing:
                entries+=1
                if entries > MAX_ENTRIES: raise ValueError('Entry limit exceeded')
                name=Path(entry.path).relative_to(root).as_posix()
                if entry.is_symlink(): raise ValueError('Symlink forbidden')
                if name == 'manifest.json':
                    if not entry.is_file(follow_symlinks=False): raise ValueError('Invalid manifest entry')
                    continue
                if not safe_name(name): raise ValueError('Nonportable/unsafe name')
                folded=name.lower()
                if folded in seen: raise ValueError('Case-insensitive path collision')
                seen.add(folded)
                if entry.is_dir(follow_symlinks=False):
                    if entry.name in {'__pycache__','target'}: raise ValueError('Generated directory')
                    pending.append(Path(entry.path))
                elif entry.is_file(follow_symlinks=False):
                    if len(candidates) >= MAX_FILES: raise ValueError('File limit exceeded')
                    size=entry.stat(follow_symlinks=False).st_size
                    if size > MAX_FILE: raise ValueError('File size limit exceeded')
                    total+=size
                    if total > MAX_TOTAL: raise ValueError('Total byte limit exceeded')
                    candidates.append((name,Path(entry.path),size))
                else: raise ValueError('Nonregular entry')
    if not candidates: raise ValueError('Empty bundle')
    files=[]
    for name,path,size in sorted(candidates):
        # Bounded read also handles a file growing after inventory. Not an atomic
        # snapshot/security sandbox: reviewed root must not have concurrent writers.
        with path.open('rb') as source: raw=source.read(size+1)
        if len(raw)!=size: raise ValueError('File changed during verification')
        files.append(dict(path=name,size=size,sha256=hashlib.sha256(raw).hexdigest()))
    return files

def verify(root, expected=None):
    root = Path(root).resolve(strict=True)
    path = root/'manifest.json'
    if path.is_symlink() or path.stat().st_size > 1024*1024: raise ValueError('Unsafe manifest')
    with path.open("rb") as source: raw = source.read(1024*1024+1)
    if len(raw)>1024*1024: raise ValueError("Manifest size limit")
    data = json.loads(raw, object_pairs_hook=unique)
    if not isinstance(data, dict) or set(data) != set(BASE)|{'files'}: raise ValueError('Unknown manifest shape')
    for key,value in BASE.items():
        if type(data[key]) is not type(value) or data[key] != value: raise ValueError('Unsupported proposal manifest')
    if canonical(data) != raw: raise ValueError('Noncanonical manifest')
    files = data['files']
    if not isinstance(files,list) or not 1 <= len(files) <= 200: raise ValueError('Invalid file count')
    names=[]
    for entry in files:
        if not isinstance(entry,dict) or set(entry) != {'path','size','sha256'}: raise ValueError('Invalid entry')
        if not safe_name(entry['path']): raise ValueError('Unsafe path')
        if type(entry['size']) is not int or not 0 <= entry['size'] <= MAX_FILE: raise ValueError('Invalid size')
        if not isinstance(entry['sha256'],str) or not re.fullmatch('[0-9a-f]{64}',entry['sha256']): raise ValueError('Invalid hash')
        names.append(entry['path'])
    if names != sorted(set(names)) or len({n.lower() for n in names}) != len(names):
        raise ValueError('Duplicate/case-colliding/unsorted paths')
    if sum(e['size'] for e in files) > MAX_TOTAL: raise ValueError('Total byte limit exceeded')
    if inventory(root) != files: raise ValueError('Inventory/content mismatch; do not regenerate to bypass failure')
    digest=hashlib.sha256(raw).hexdigest()
    if expected is not None and expected != digest: raise ValueError('Expected bundle hash mismatch')
    return digest

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('root')
    p.add_argument('expected_sha256',nargs='?')
    p.add_argument('--write-proposal-manifest',action='store_true')
    a=p.parse_args()
    root=Path(a.root).resolve(strict=True)
    if a.write_proposal_manifest:
        if a.expected_sha256: raise ValueError('Do not combine verification pin and write mode')
        # Explicit authoring only; do not accidentally replace approved/other manifest.
        old=root/'manifest.json'
        if old.is_symlink(): raise ValueError('Manifest symlink forbidden')
        if old.exists():
            if old.stat().st_size > 1024*1024: raise ValueError('Manifest size limit')
            with old.open("rb") as source: previous=source.read(1024*1024+1)
            if len(previous)>1024*1024: raise ValueError("Manifest size limit")
            data=json.loads(previous,object_pairs_hook=unique)
            if not isinstance(data,dict) or any(type(data.get(k)) is not type(v) or data.get(k)!=v for k,v in BASE.items()): raise ValueError('Refuse to overwrite another/approved manifest')
        raw=canonical(dict(BASE,files=inventory(root)))
        old.write_bytes(raw)
        print('WROTE PROPOSAL ONLY; requires cross-project review')
    print('Verified proposal bundle SHA256:', verify(root,a.expected_sha256))

if __name__=='__main__':
    try: main()
    except (OSError,ValueError,TypeError,KeyError,RecursionError) as exc:
        print('Verification failed:',exc,file=sys.stderr);sys.exit(1)
