import sys
sys.dont_write_bytecode=True
import copy,json,math,struct,unittest
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT/'tools'))
import metadata_check as m
import wire_rules as w

class ReviewRevisionTests(unittest.TestCase):
    def base(self):return json.loads((ROOT/'fixtures/metadata.json').read_bytes())
    def test_metadata_and_cut(self):
        d=self.base();m.validate((ROOT/'fixtures/metadata.json').read_bytes())
        self.assertEqual((ROOT/'fixtures/metadata.json').read_bytes(),(ROOT/'cases/valid-minimal.json').read_bytes())
        for cut in [[0],[1],[2]]:m.selection_check(d,cut)
        for cut in [[],[0,1],[0,0],[999]]:
            with self.assertRaises(ValueError):m.selection_check(d,cut)
    def test_membership_areas_and_unsupported_topology(self):
        for mutate in [lambda d:d['export_planes'][0].update(exhaust_system_id=99),lambda d:d['export_planes'][0].update(boundary_ids=[1]),lambda d:d['nodes'][0].update(configured_degrees_of_freedom=None),lambda d:d['nodes'][3].update(state_representation='simulated_lumped'),lambda d:d['boundaries'][0]['upstream_area'].update(value_m2=.01),lambda d:d['boundaries'].append(dict(d['boundaries'][0],id=99)),lambda d:d['nodes'][1].update(participation='unused')]:
            d=self.base();mutate(d)
            with self.assertRaises(ValueError):m.validate(json.dumps(d).encode())
    def test_empty_fields_and_pressure(self):
        expected=json.loads((ROOT/'fixtures/expected.json').read_text());raw=(ROOT/'fixtures/nodes.bin').read_bytes()
        self.assertEqual(len(raw),320)
        for i,(values,flags) in enumerate(zip(expected['node_values'],expected['node_flags'])):
            decoded=struct.unpack_from('<7d6I',raw,i*80)
            self.assertEqual(tuple(values),decoded[:7]);self.assertEqual(tuple(flags),decoded[7:12]);w.node_fields(values,flags)
        self.assertEqual(expected['node_values'][0][0],2.5/(.5*5*.001))
        for values,flags in [([0.,0.,1.,0.,0.,0.,0.],[1,1,1,1,1]),([0.,0.,1.,1.,0.,0.,0.],[1,1,1,1,32]),([0.,0.,1.,0.,-0.,0.,0.],[1,1,1,1,32])]:
            with self.assertRaises(ValueError):w.node_fields(values,flags)
    def test_terminal_records(self):
        raw=(ROOT/'fixtures/records.bin').read_bytes();offset=0;frames=[]
        while offset<len(raw):
            size,kind,flags,reserved,seq=struct.unpack_from('<IBBHQ',raw,offset)
            self.assertEqual((flags,reserved,seq),(0,0,len(frames)))
            payload=raw[offset+16:offset+16+size];self.assertEqual(len(payload),size)
            frames.append((kind,payload));offset+=16+size
        self.assertEqual([k for k,p in frames],[1,2,3])
        self.assertEqual(struct.unpack('<QQdd',frames[1][1]),(1,2,.125,.375))
        self.assertEqual(struct.unpack('<QdII',frames[2][1]),(3,.5,1,0))
        self.assertEqual(w.terminal_gap(1,.125,3,.5),(1,2,.125,.375))
        self.assertIsNone(w.terminal_gap(0,0.,0,0.))
        for args in [(1,.125,1,.25),(1,.125,2,.125),(3,.5,2,.25)]:
            with self.assertRaises(ValueError):w.terminal_gap(*args)
    def test_tolerance_edges(self):
        for a,h in [(1.,.125),(1e8,1.),(0.,1e-300)]:
            t=w.time_tolerance(a,a,h);self.assertGreater(t,0)
            if a:
                inside=a+t
                while abs(a-inside)>t:inside=math.nextafter(inside,a)
                outside=math.nextafter(inside,math.inf)
                self.assertLessEqual(abs(a-inside),t);self.assertGreater(abs(a-outside),t)
        with self.assertRaises(ValueError):w.time_tolerance(0.,0.,float.fromhex('0x0.0000000000001p-1022'))
