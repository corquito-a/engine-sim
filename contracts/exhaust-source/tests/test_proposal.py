import sys
sys.dont_write_bytecode=True
import hashlib
import importlib.util
import json
from pathlib import Path
import struct
import tempfile
import unittest
ROOT=Path(__file__).resolve().parents[1]
spec=importlib.util.spec_from_file_location('proposal_verify',ROOT/'tools/verify.py')
v=importlib.util.module_from_spec(spec)
spec.loader.exec_module(v)

class ProposalTests(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root=Path(self.tmp.name)
        (self.root/'sample.txt').write_bytes(b'proposal\n')
        self.data=dict(v.BASE,files=v.inventory(self.root))
        self.save()
    def save(self):
        (self.root/'manifest.json').write_bytes(v.canonical(self.data))
    def test_verified_and_pin(self):
        digest=v.verify(self.root)
        self.assertEqual(v.verify(self.root,digest),digest)
        with self.assertRaises(ValueError):v.verify(self.root,'0'*64)
    def test_modified(self):
        (self.root/'sample.txt').write_bytes(b'modified\n')
        with self.assertRaises(ValueError):v.verify(self.root)
    def test_extra_and_missing(self):
        (self.root/'extra.txt').touch()
        with self.assertRaises(ValueError):v.verify(self.root)
        (self.root/'extra.txt').unlink();(self.root/'sample.txt').unlink()
        with self.assertRaises(ValueError):v.verify(self.root)
    def test_unsafe_paths(self):
        for name in ['../outside','/outside','a/../b','.git/config','a\\b','C:/file','manifest.json']:
            self.data['files'][0]['path']=name;self.save()
            with self.assertRaises(ValueError):v.verify(self.root)
    def test_duplicates(self):
        self.data['files']*=2;self.save()
        with self.assertRaises(ValueError):v.verify(self.root)
    def test_duplicate_json_key(self):
        (self.root/'manifest.json').write_bytes(b'{"bundle":"x","bundle":"y"}\n')
        with self.assertRaises(ValueError):v.verify(self.root)
    def test_noncanonical(self):
        (self.root/'manifest.json').write_text(json.dumps(self.data,indent=2))
        with self.assertRaises(ValueError):v.verify(self.root)
    def test_unknown_proposal(self):
        self.data['proposal']=99;self.save()
        with self.assertRaises(ValueError):v.verify(self.root)
    def test_symlink(self):
        (self.root/'sample.txt').unlink()
        try:(self.root/'sample.txt').symlink_to(ROOT/'README.txt')
        except OSError:self.skipTest('symlinks unavailable')
        with self.assertRaises(ValueError):v.verify(self.root)
    def test_generated_directory(self):
        (self.root/'__pycache__').mkdir()
        with self.assertRaises(ValueError):v.verify(self.root)
    def test_wire_size_arithmetic(self):
        # Arithmetic guard, not a decoder or authoritative binary fixture.
        for fmt,size in [('<8sHHHH32sII16s',72),('<IBBHQ',16),('<QdddddII',56),
                         ('<7d6I',80),('<ddII',24),('<IId',16),('<QQdd',32),('<QdII',24)]:
            self.assertEqual(struct.calcsize(fmt),size)
    def test_schema_is_structured_proposal(self):
        schema=json.loads((ROOT/'metadata.schema.json').read_text())
        self.assertFalse(schema['additionalProperties'])
        self.assertEqual(schema['properties']['schema_version']['const'],'0.1.0-rc1')
        self.assertEqual(set(schema['required']),set(schema['properties'])-{'capture_provenance'})

if __name__=='__main__':unittest.main()
