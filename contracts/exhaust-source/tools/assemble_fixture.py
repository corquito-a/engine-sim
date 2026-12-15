"""Assemble a synthetic complete recording OUTSIDE the bundle after verification.
Usage: python3 -B tools/assemble_fixture.py BUNDLE EXPECTED_HASH OUTPUT
No producer/exporter or general binary decoder is implemented here.
"""
import sys
sys.dont_write_bytecode=True
from pathlib import Path
import struct
import verify
import metadata_check

def assemble(root,expected,output):
    root=Path(root).resolve();output=Path(output).resolve()
    if output==root or root in output.parents:raise ValueError('Output must be outside bundle')
    verify.verify(root,expected)
    metadata=(root/'fixtures/metadata.json').read_bytes()
    metadata_check.validate(metadata)
    header=struct.pack('<8sHHHH32sII16s',b'EXHSRC\r\n',0,1,0,0,bytes.fromhex(expected),len(metadata),0,bytes(range(1,17)))
    output.write_bytes(header+metadata+(root/'fixtures/records.bin').read_bytes())
if __name__=='__main__':
    if len(sys.argv)!=4:raise SystemExit(__doc__)
    assemble(*sys.argv[1:])
