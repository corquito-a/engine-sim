#!/usr/bin/env python3
"""Bounded proposal metadata check. Implements THIS schema subset + semantic rules;
not a general JSON Schema validator or binary decoder. Python stdlib only.
"""
import sys
sys.dont_write_bytecode=True
import argparse
import json
import math
from pathlib import Path

LIMIT=1048576

def unique(pairs):
    result={}
    for key,value in pairs:
        if key in result: raise ValueError('Duplicate JSON key')
        result[key]=value
    return result

def parse(raw):
    if not 1 <= len(raw) <= LIMIT: raise ValueError('Metadata byte limit')
    text=raw.decode('utf-8')
    # Pre-parse container depth, respecting quoted strings/escapes.
    quoted=False;escaped=False;depth=0
    for ch in text:
        if quoted:
            if escaped: escaped=False
            elif ch=='\\': escaped=True
            elif ch=='"': quoted=False
        elif ch=='"': quoted=True
        elif ch in '[{':
            depth+=1
            if depth>16: raise ValueError('Metadata nesting limit')
        elif ch in ']}': depth-=1
    def constant(_): raise ValueError('Nonfinite JSON literal')
    data=json.loads(text,object_pairs_hook=unique,parse_constant=constant)
    def scalar_check(x):
        if isinstance(x,str):
            if '\0' in x or any(0xd800<=ord(c)<=0xdfff for c in x): raise ValueError('Invalid Unicode scalar/NUL')
        elif isinstance(x,dict):
            for k,v in x.items():scalar_check(k);scalar_check(v)
        elif isinstance(x,list):
            for item in x:scalar_check(item)
        elif type(x) in (int,float):
            try: finite=math.isfinite(x)
            except OverflowError: finite=False
            if not finite: raise ValueError('Nonfinite/unrepresentable JSON number')
    scalar_check(data)
    return data

def structural(value,schema):
    allowed={'$schema','$id','$comment','type','properties','required','additionalProperties',
             'items','minItems','maxItems','minimum','maximum','exclusiveMinimum',
             'enum','const','minLength','maxLength','anyOf'}
    if set(schema)-allowed: raise ValueError('Unsupported schema keyword: review validator')
    if 'anyOf' in schema:
        for option in schema['anyOf']:
            try:structural(value,option);break
            except ValueError:pass
        else: raise ValueError('No anyOf alternative matches')
    if 'const' in schema and value!=schema['const']:raise ValueError('const mismatch')
    if 'enum' in schema and value not in schema['enum']:raise ValueError('enum mismatch')
    kind=schema.get('type')
    matches={'object':type(value) is dict,'array':type(value) is list,
             'integer':type(value) is int,'number':type(value) in (int,float),
             'string':type(value) is str,'null':value is None}
    if kind and not matches[kind]:raise ValueError('type mismatch: '+kind)
    if kind=='object':
        props=schema['properties']
        if set(schema['required'])-set(value):raise ValueError('Missing property')
        if schema['additionalProperties'] is False and set(value)-set(props):raise ValueError('Unknown property')
        for key,item in value.items():structural(item,props[key])
    if kind=='array':
        if not schema.get('minItems',0)<=len(value)<=schema.get('maxItems',LIMIT):raise ValueError('Array bound')
        for item in value:structural(item,schema['items'])
    if kind=='string' and not schema.get('minLength',0)<=len(value)<=schema.get('maxLength',LIMIT):raise ValueError('String bound')
    if kind in ('integer','number'):
        if 'minimum' in schema and value<schema['minimum']:raise ValueError('Below minimum')
        if 'maximum' in schema and value>schema['maximum']:raise ValueError('Above maximum')
        if 'exclusiveMinimum' in schema and value<=schema['exclusiveMinimum']:raise ValueError('Below exclusive minimum')

def semantic(data):
    def indexed(name,key='id'):
        rows=data[name]; result={row[key]:row for row in rows}
        if len(result)!=len(rows):raise ValueError('Duplicate '+name+' identity')
        return result
    nodes=indexed('nodes'); indexed('cylinders');indexed('boundaries')
    planes=indexed('export_planes');geometry=indexed('geometry','component_id')
    kinds={'cylinder_to_runner':('cylinder','runner'),
           'runner_to_collector':('runner','collector'),
           'collector_to_atmosphere':('collector','atmosphere')}
    present=set()
    for boundary in data['boundaries']:
        up=nodes.get(boundary['upstream_node_id']); down=nodes.get(boundary['downstream_node_id'])
        if not up or not down or (up['kind'],down['kind'])!=kinds[boundary['kind']]:raise ValueError('Boundary endpoint mismatch')
        if boundary['export_plane_id'] not in planes:raise ValueError('Unresolved export plane')
        present.add(boundary['kind'])
    if present!=set(kinds):raise ValueError('All boundary types required')
    for cylinder in data['cylinders']:
        up=nodes.get(cylinder['cylinder_node_id']);down=nodes.get(cylinder['runner_node_id'])
        if not up or not down or up['kind']!='cylinder' or down['kind']!='runner':raise ValueError('Cylinder node mapping')
        if not any(b['kind']=='cylinder_to_runner' and b['upstream_node_id']==up['id'] and b['downstream_node_id']==down['id'] for b in data['boundaries']):raise ValueError('Missing cylinder boundary')
    for row in geometry.values():
        if any(n not in nodes for n in row['node_ids']):raise ValueError('Unresolved geometry node')
    if not geometry and any(p['upstream_geometry_status']!='unavailable' for p in planes.values()):
        raise ValueError('Empty geometry must be explicitly unavailable')
    for plane in planes.values():
        refs=plane['included_upstream_components']
        if len(set(refs))!=len(refs) or any(c not in geometry for c in refs):raise ValueError('Invalid upstream components')
        if plane['upstream_geometry_status']=='unavailable' and refs:raise ValueError('Unavailable geometry cannot claim components')

def validate(raw):
    data=parse(raw)
    schema=json.loads((Path(__file__).resolve().parents[1]/'metadata.schema.json').read_text())
    structural(data,schema);semantic(data)
    return data

if __name__=='__main__':
    try:
        p=argparse.ArgumentParser(description=__doc__);p.add_argument('file');a=p.parse_args()
        with open(a.file,'rb') as source:raw=source.read(LIMIT+1)
        validate(raw);print('Proposal metadata structural + semantic checks passed')
    except (OSError,ValueError,TypeError,KeyError,OverflowError,RecursionError) as exc:
        print('Metadata rejected:',exc,file=sys.stderr);sys.exit(1)
