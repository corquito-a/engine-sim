import sys
sys.dont_write_bytecode=True
import importlib.util
import json
import math
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
ROOT=Path(__file__).resolve().parents[1]
def load(name):
    spec=importlib.util.spec_from_file_location(name,ROOT/'tools'/(name+'.py'))
    m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m);return m
v=load('verify');meta=load('metadata_check');rules=load('wire_rules')

class CorrectionTests(unittest.TestCase):
    def test_metadata_corpus(self):
        cases=json.loads((ROOT/'cases/expected.json').read_text())['cases']
        for case in cases:
            with self.subTest(case=case['file']):
                raw=(ROOT/'cases'/case['file']).read_bytes()
                if case['valid']:meta.validate(raw)
                else:
                    with self.assertRaises(ValueError):meta.validate(raw)
    def test_json_lexical_and_bounds(self):
        for raw in [b'{"a":1,"a":2}',b'{"a":NaN}',b'{"a":1e9999}',b'['*17+b'0'+b']'*17,b'\xef\xbb\xbf{}']:
            with self.subTest(raw=raw):
                with self.assertRaises(ValueError):meta.parse(raw)
        with self.assertRaises(ValueError):meta.parse(b' '*(1048576+1))
    def test_geometry_status(self):
        x=json.loads((ROOT/'cases/valid-minimal.json').read_text())
        x['export_planes'][0]['upstream_geometry_status']='provided'
        with self.assertRaises(ValueError):meta.validate(json.dumps(x).encode())
    def test_portable_names(self):
        for name in ['CON.txt','con','a/LPT9.bin','file.','.GIT/config','a/aux.x']:
            self.assertFalse(v.safe_name(name),name)
        self.assertTrue(v.safe_name('metadata.schema.json'))
    def test_case_collision(self):
        with tempfile.TemporaryDirectory() as t:
            root=Path(t);(root/'A.txt').write_text('a');(root/'a.txt').write_text('b')
            if len(list(root.iterdir()))<2:self.skipTest('Case-insensitive filesystem')
            with self.assertRaises(ValueError):v.inventory(root)
    def test_case_directory_collision(self):
        with tempfile.TemporaryDirectory() as t:
            root=Path(t);(root/'A').mkdir();(root/'a').mkdir(exist_ok=True)
            if len(list(root.iterdir()))<2:self.skipTest('Case-insensitive filesystem')
            with self.assertRaises(ValueError):v.inventory(root)
    def test_limit_before_content_read(self):
        with tempfile.TemporaryDirectory() as t:
            root=Path(t)
            for name in ['a','b','c']:(root/name).write_text('x')
            with patch.object(v,'MAX_FILES',2),patch.object(Path,'open',side_effect=AssertionError('Content read before discovery rejection')):
                with self.assertRaises(ValueError):v.inventory(root)
    def test_total_before_content_read(self):
        with tempfile.TemporaryDirectory() as t:
            root=Path(t);(root/'file').write_text('1234')
            with patch.object(v,'MAX_TOTAL',3),patch.object(Path,'open',side_effect=AssertionError('Unexpected read')):
                with self.assertRaises(ValueError):v.inventory(root)
    def test_entry_budget(self):
        with tempfile.TemporaryDirectory() as t:
            root=Path(t)
            for name in ['a','b','c']:(root/name).mkdir()
            with patch.object(v,'MAX_ENTRIES',2):
                with self.assertRaises(ValueError):v.inventory(root)
    def test_clock_progress(self):
        self.assertFalse(rules.contiguous(0.,1e-13,0.,1e-13))
        self.assertFalse(rules.contiguous(1e9,1e-6,1e9,1e-6))
        self.assertTrue(rules.contiguous(0.,5e-5,5e-5,5e-5))
        self.assertFalse(rules.contiguous(0.,5e-5,6e-5,5e-5))
        self.assertLessEqual(rules.time_tolerance(1e9,1e9,1e-6),1e-6/1024)
    def test_aggregate(self):
        self.assertEqual(rules.aggregate([(1.,2.,1),(3.,4.,1)]),(4.,6.,1))
        self.assertEqual(rules.aggregate([(1e308,0.,1),(1e308,0.,1)]),(0.,0.,4))
        self.assertEqual(rules.aggregate([(0.,0.,2),(3.,4.,1)]),(0.,0.,18))
    def test_phase_mapping(self):
        self.assertEqual(rules.PI, math.pi)
        self.assertEqual(rules.PI.hex(), "0x1.921fb54442d18p+1")
        crank,cycle,rpm=rules.phases(-rules.PI/2,-2*rules.PI)
        self.assertAlmostEqual(crank,rules.PI/2);self.assertAlmostEqual(cycle,rules.PI/2)
        self.assertAlmostEqual(rpm,60.)
        self.assertLess(rules.phases(rules.PI/2,2*rules.PI)[2],0)
        self.assertEqual(rules.phases(4*rules.PI,0.)[:2],(0.,0.))
        for theta in [-1e-20,0.,1e-20,-1e6,1e6]:
            a,b,_=rules.phases(theta,0.)
            self.assertTrue(0<=a<2*rules.PI and 0<=b<4*rules.PI)
    def test_capacity_arithmetic(self):
        a=64*10+24*9;standard=56+a;detailed=standard+8*(16+a)
        self.assertEqual((standard,detailed),(912,7888))
        self.assertEqual(detailed*20000,157760000)
        maximum=56+64*256+24*384+16*256+64*(16+64*256+24*384)
        self.assertEqual(maximum,1669176)
        self.assertEqual((8388608-8)//maximum,5)

if __name__=='__main__':unittest.main()
