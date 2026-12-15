import sys
sys.dont_write_bytecode=True
from pathlib import Path
import json,unittest
ROOT=Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT/'tools'))
import fixture_codec as codec
import metadata_check as meta

class BinarySuiteTests(unittest.TestCase):
    def test_every_declared_binary_case(self):
        suite=json.loads((ROOT/'fixtures/suite.json').read_text())
        # Parser tests use a deterministic expected identity; distribution assembly
        # substitutes the independently verified manifest hash, never changes payloads.
        digest='ab'*32
        for case in suite['cases']:
            with self.subTest(case=case['name']):
                metadata=(ROOT/'fixtures'/case['metadata']).read_bytes()
                raw=codec.assemble(metadata,(ROOT/'fixtures'/case['records']).read_bytes(),digest,case['header_mutations'])
                try:
                    result=codec.decode(raw,digest)
                    if case['selected_boundary_ids'] is not None:
                        try:meta.selection_check(json.loads(metadata),case['selected_boundary_ids'])
                        except ValueError:raise codec.Rejected('selection_invalid')
                    category='accepted'
                except codec.Rejected as error:category=error.category;result=None
                self.assertEqual(category,case['category'])
                if category=='accepted':self.assertEqual(result,case['expected'])
