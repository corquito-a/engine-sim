"""Authoring only: deterministically write synthetic fixtures, NOT a verification gate.
Expected categories below are declared cases, not inferred from decoder results.
"""
import copy,json,struct
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
P=lambda fmt,*v:struct.pack('<'+fmt,*v)
def frame(kind,seq,payload):return P('IBBHQ',len(payload),kind,0,0,seq)+payload
def node(v=(1000.,300.,.001,1.,0.,1.,0.),f=(1,1,1,1,1)):return P('7d6I',*v,*f,0)
def main():
    root=ROOT/'fixtures';root.mkdir(exist_ok=True)
    md=json.loads((ROOT/'cases/valid-minimal.json').read_bytes())
    # Explicit source geometry and reservoir tags; configured inlet remains consumer-owned.
    md['boundaries'][0]['upstream_area']=dict(value_m2=.005,meaning='cylinder_bore_cross_section',provenance='derived',source='synthetic bore-derived area, not valve area',area_kind='derived_physical')
    md['boundaries'][0]['downstream_area']=dict(value_m2=.0015,meaning='duct_cross_section',provenance='configured',source='synthetic runner duct',area_kind='configured_physical')
    md['boundaries'][2]['downstream_area']=dict(value_m2=10.,meaning='reservoir_placeholder',provenance='configured',source='synthetic atmosphere reservoir model area, never acoustic area',area_kind='reservoir_placeholder')
    md['capture_provenance']=dict(producer_commit='synthetic-not-a-real-capture',engine_asset_sha256='0'*64,numerical_mode='legacy',control_schedule_sha256='1'*64)
    atm=node((101325.,300.,0.,0.,0.,0.,0.),(1,1,2,2,2))
    ns=node((1000.,0.,.001,0.,0.,0.,0.),(1,8,1,1,32))+node((0.,0.,.002,0.,0.,0.,0.),(1,1,1,1,32))+node()+atm
    tr=P('ddII',.25,.125,1,0)*3
    def sample(nodes=ns,trans=tr,index=0,start=0.,dt=.125,events=b'',sub=b'',steps=0):return P('QdddddII',index,start,dt,1000.,0.,0.,len(events)//16,steps)+nodes+trans+events+sub
    def block(s):return frame(1,0,P('II',1,0)+s)
    end=lambda seq=1,index=1,time=.125,reason=0:frame(3,seq,P('QdII',index,time,reason,0))
    normal=block(sample())+end()
    cases=[]
    def add(name,records=normal,category='accepted',metadata=None,mutations=None,expected=None,selection=None):
        rec=name+'.records.bin';(root/rec).write_bytes(records)
        metadata=md if metadata is None else metadata
        met=name+'.metadata.json';(root/met).write_text(json.dumps(metadata,sort_keys=True,separators=(',',':'))+'\n')
        row=dict(name=name,metadata=met,records=rec,category=category,header_mutations=mutations or [],expected=expected,selected_boundary_ids=selection)
        cases.append(row)
    expected=dict(samples=[dict(index=0,time_hex='0x0.0p+0',dt_hex='0x1.0000000000000p-3')],next_index=1,end_time_hex='0x1.0000000000000p-3',reason=0)
    add('standard-empty-fields',expected=expected)
    for name,offset,value in [('header-magic',0,b'BADMAGIC'),('header-major',8,P('H',1)),('header-minor',10,P('H',2)),('header-patch',12,P('H',1)),('header-flags',14,P('H',1)),('header-old-identity',16,bytes.fromhex('487ff1c87d4b8a9c431ee966a5e1ee33d3425e7d788af6c6aed292fc1b170a51')),('header-ascii-digest',16,b'0'*64),('header-reserved',52,P('I',1)),('header-zero-session',56,b'\0'*16),('header-metadata-size',48,P('I',1048577))]:
        add(name,category='header_invalid',mutations=[dict(offset=offset,hex=value.hex())])
    for name,mutate in [('unknown-metadata',lambda d:d.update(unknown=True)),('duplicate-plane-boundary',lambda d:d['export_planes'][0].update(boundary_ids=[0,0])),('unknown-system',lambda d:d['export_planes'][0].update(exhaust_system_id=99)),('unused-system',lambda d:d['exhaust_systems'][0].update(included=False)),('area-tag',lambda d:d['boundaries'][0]['upstream_area'].update(area_kind='unavailable')),('dof-null',lambda d:d['nodes'][0].update(configured_degrees_of_freedom=None)),('unsupported-branch',lambda d:d['boundaries'].append(dict(d['boundaries'][0],id=99))),('provenance-extra',lambda d:d['capture_provenance'].update(unknown='x'))]:
        d=copy.deepcopy(md);mutate(d);add(name,metadata=d,category='metadata_invalid')
    for name,off,fmt,value in [('negative-zero-pressure',0,'d',-0.),('negative-zero-empty-mix',32,'d',-0.),('flags-zero',56,'I',0),('flags-valid-reason',56,'I',3),('flags-aggregate',56,'I',16),('empty-valid-composition',72,'I',1),('nonempty-undefined',160+72,'I',32),('node-reserved',76,'I',1),('negative-pressure',0,'d',-1.),('nan-pressure',0,'d',float('nan'))]:
        changed=bytearray(ns);struct.pack_into('<'+fmt,changed,off,value);add(name,block(sample(nodes=bytes(changed)))+end(),category='sample_invalid')
    add('reason-combination',block(sample(nodes=node((0.,300.,.001,1.,0.,1.,0.),(6,1,1,1,1))+ns[80:]))+end(),expected=expected)
    add('empty-capture',end(seq=0,index=0,time=0.),expected=dict(samples=[],next_index=0,end_time_hex='0x0.0p+0',reason=0))
    add('producer-error',block(sample())+end(reason=2),category='producer_error_end')
    add('missing-end',block(sample()),category='incomplete_stream')
    add('truncated-record',normal[:-1],category='incomplete_stream')
    add('trailing-bytes',normal+b'x',category='framing_invalid')
    gap=frame(2,1,P('QQdd',1,2,.125,.375))
    exp=copy.deepcopy(expected);exp.update(next_index=3,end_time_hex='0x1.0000000000000p-1',reason=1)
    add('unequal-terminal-gap',block(sample())+gap+end(2,3,.5,1),expected=exp)
    add('all-lost',frame(2,0,P('QQdd',0,2,0.,.375))+end(1,2,.375,1),expected=dict(samples=[],next_index=2,end_time_hex='0x1.8000000000000p-2',reason=1))
    for name,count,start,duration in [('gap-zero-count',0,.125,.375),('gap-zero-duration',2,.125,0.),('gap-wrong-start',2,.25,.375),('gap-index-overflow',2**64-1,.125,.375)]:
        add(name,block(sample())+frame(2,1,P('QQdd',1,count,start,duration))+end(2,3,.5,1),category='clock_invalid')
    add('end-wrong-index',block(sample())+end(index=2),category='clock_invalid')
    add('end-wrong-time',block(sample())+end(time=.25),category='clock_invalid')
    add('event-at-end',block(sample(events=P('IId',0,0,.125)))+end(),category='sample_invalid')
    detail=copy.deepcopy(md);detail['profile']='detailed'
    sub=P('dd',0.,.125)+ns+tr
    add('detailed',block(sample(sub=sub,steps=1))+end(),metadata=detail,expected=expected)
    changed=bytearray(ns);struct.pack_into('<d',changed,0,1001.)
    add('detailed-final-state',block(sample(sub=P('dd',0.,.125)+bytes(changed)+tr,steps=1))+end(),metadata=detail,category='sample_invalid')
    subtr=P('ddII',.5,.125,1,0)+tr[24:]
    add('detailed-aggregate',block(sample(sub=P('dd',0.,.125)+ns+subtr,steps=1))+end(),metadata=detail,category='sample_invalid')
    for name,cut,cat in [('cut-complete',[0],'accepted'),('cut-incomplete',[],'selection_invalid'),('cut-overlapping',[0,1],'selection_invalid'),('cut-duplicate',[0,0],'selection_invalid')]:add(name,expected=expected if cat=='accepted' else None,category=cat,selection=cut)
    for name,pos,value in [('record-unknown-type',4,b'\x09'),('record-sequence',8,P('Q',3)),('record-flags',5,b'\x01')]:
        raw=bytearray(normal);raw[pos:pos+len(value)]=value;add(name,bytes(raw),category='framing_invalid')
    for name,fmt,offset,value in [('transfer-negative-zero','d',0,-0.),('transfer-unknown-flag','I',16,32),('transfer-partial-without-reason','I',16,16)]:
        changed=bytearray(tr);struct.pack_into('<'+fmt,changed,offset,value)
        add(name,block(sample(trans=bytes(changed)))+end(),category='sample_invalid')
    add('event-zero-offset',block(sample(events=P('IId',0,0,0.)))+end(),expected=expected)
    # Composition inside/outside1e-9, each fraction remains in domain.
    for name,oxygen,cat in [('composition-inside',0.5000000005,'accepted'),('composition-outside',0.500000002,'sample_invalid')]:
        changed=node((1000.,300.,.001,1.,.5,0.,oxygen))+ns[80:]
        add(name,block(sample(nodes=changed))+end(),category=cat,expected=expected if cat=='accepted' else None)
    invalid_parent=P('ddII',0.,0.,18,0)*3
    invalid_sub=P('ddII',0.,0.,2,0)*3
    add('detailed-missing-aggregate',block(sample(trans=invalid_parent,sub=P('dd',0.,.125)+ns+invalid_sub,steps=1))+end(),metadata=detail,expected=expected)
    add('substep-aggregate-forbidden',block(sample(trans=invalid_parent,sub=P('dd',0.,.125)+ns+invalid_parent,steps=1))+end(),metadata=detail,category='sample_invalid')
    # A second independent exhaust system; selected cut covers both paths.
    multi=copy.deepcopy(md)
    second_nodes=[]
    for n in md['nodes']:
        n=copy.deepcopy(n);n['id']+=4;second_nodes.append(n)
    multi['nodes']+=second_nodes
    multi['cylinders'].append(dict(id=1,bank_id=1,cylinder_node_id=4,runner_node_id=5,exhaust_system_id=1,source_scope='included'))
    multi['exhaust_systems'].append(dict(id=1,included=True))
    for b in md['boundaries']:
        b=copy.deepcopy(b);b['id']+=3;b['upstream_node_id']+=4;b['downstream_node_id']+=4;b['export_plane_id']+=3;multi['boundaries'].append(b)
    for plane in md['export_planes']:
        plane=copy.deepcopy(plane);plane['id']+=3;plane['exhaust_system_id']=1;plane['boundary_ids']=[x+3 for x in plane['boundary_ids']];multi['export_planes'].append(plane)
    multi_records=block(sample(nodes=ns+ns,trans=tr+tr))+end()
    add('multi-system-complete',multi_records,metadata=multi,selection=[0,3],expected=expected)
    add('multi-system-incomplete',multi_records,metadata=multi,selection=[0],category='selection_invalid')
    (root/'suite.json').write_text(json.dumps(dict(format='exhaust-source-fixtures-v2',session_id_hex=bytes(range(1,17)).hex(),cases=cases),indent=2)+'\n')
    print('Wrote',len(cases),'synthetic binary templates')
if __name__=='__main__':main()
