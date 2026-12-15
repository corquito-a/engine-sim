"""Verify canonical bundle, assemble corpus outside it and run Python reference.
Usage: python3 -B tools/run_fixtures.py BUNDLE EXPECTED_HASH OUTPUT_DIRECTORY
Outputs never belong to the contract manifest. No production/Rust claim.
"""
import sys
sys.dont_write_bytecode=True
import json
from pathlib import Path
import verify
import fixture_codec as codec
import metadata_check as meta

def run(root,digest,output):
    root=Path(root).resolve();output=Path(output).resolve()
    if output==root or root in output.parents:raise ValueError('Output must be outside bundle')
    verify.verify(root,digest)
    output.mkdir(parents=True,exist_ok=True)
    suite=json.loads((root/'fixtures/suite.json').read_text());results=[]
    for case in suite['cases']:
        metadata=(root/'fixtures'/case['metadata']).read_bytes()
        raw=codec.assemble(metadata,(root/'fixtures'/case['records']).read_bytes(),digest,case['header_mutations'])
        (output/(case['name']+'.exhsrc')).write_bytes(raw)
        try:
            decoded=codec.decode(raw,digest)
            if case['selected_boundary_ids'] is not None:
                try:meta.selection_check(json.loads(metadata),case['selected_boundary_ids'])
                except ValueError:raise codec.Rejected('selection_invalid')
            category='accepted'
        except codec.Rejected as error:category=error.category;decoded=None
        if category!=case['category'] or (category=='accepted' and decoded!=case['expected']):raise ValueError('Fixture mismatch: '+case['name'])
        results.append(dict(name=case['name'],category=category))
    (output/'results.json').write_text(json.dumps(results,indent=2)+'\n')
    print('PASS:',len(results),'binary cases; Python reference only')
if __name__=='__main__':
    if len(sys.argv)!=4:raise SystemExit(__doc__)
    run(*sys.argv[1:])
