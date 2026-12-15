"""Bounded synthetic WIRE conformance reference, NOT a production streaming decoder.
Python binary64 round-to-nearest arithmetic is required. No unsafe/native code.
"""
import math
import struct
import metadata_check as meta
import wire_rules as rules

class Rejected(ValueError):
    def __init__(self, category):
        self.category=category
        super().__init__(category)

def require(ok,category):
    if not ok:raise Rejected(category)

def header(metadata,digest):
    return struct.pack('<8sHHHH32sII16s',b'EXHSRC\r\n',0,1,0,0,bytes.fromhex(digest),len(metadata),0,bytes(range(1,17)))

def assemble(metadata,records,digest,mutations=()):
    data=bytearray(header(metadata,digest)+metadata+records)
    for change in mutations:
        off=change['offset'];value=bytes.fromhex(change['hex'])
        data[off:off+len(value)]=value
    return bytes(data)

class Cursor:
    def __init__(self,raw):self.raw=raw;self.pos=0
    def take(self,size):
        require(size<=len(self.raw)-self.pos,'framing_invalid')
        raw=self.raw[self.pos:self.pos+size];self.pos+=size;return raw
    def unpack(self,fmt):return struct.unpack(fmt,self.take(struct.calcsize(fmt)))
    def done(self):require(self.pos==len(self.raw),'framing_invalid')

def zero_ok(value):return value!=0 or math.copysign(1,value)>0

def nodes(c,metadata):
    start=c.pos
    for node in metadata['nodes']:
        fields=c.unpack('<7d6I');values=fields[:7];flags=fields[7:12]
        require(fields[-1]==0,'sample_invalid')
        try:rules.node_fields(values,flags)
        except ValueError:raise Rejected('sample_invalid')
        if node['state_representation']=='atmosphere_placeholder':
            require(flags[2:]==(2,2,2),'sample_invalid')
    return c.raw[start:c.pos]

def transfers(c,count,parent):
    result=[]
    for _ in range(count):
        f,r,flags,reserved=c.unpack('<ddII')
        require(reserved==0 and all(math.isfinite(v) and v>=0 and zero_ok(v) for v in [f,r]),'sample_invalid')
        if flags==1:pass
        else:
            require(flags!=0 and flags & ~(30 if parent else 14)==0,'sample_invalid')
            require(flags & 14 != 0,'sample_invalid')
            require(f==0 and r==0,'sample_invalid')
        result.append((f,r,flags))
    return result

def close(a,b,h):
    try:return abs(a-b)<=rules.time_tolerance(a,b,h)
    except ValueError:return False

def decode(raw,digest):
    require(len(raw)<=16*1024*1024,'framing_invalid')
    require(len(raw)>=72,'incomplete_stream')
    magic,major,minor,patch,flags,identity,size,reserved,session=struct.unpack_from('<8sHHHH32sII16s',raw)
    require(magic==b'EXHSRC\r\n' and (major,minor,patch)==(0,1,0) and flags==0 and identity==bytes.fromhex(digest) and reserved==0 and any(session) and 1<=size<=1048576,'header_invalid')
    require(len(raw)>=72+size,'incomplete_stream')
    try:metadata=meta.validate(raw[72:72+size])
    except (ValueError,KeyError,TypeError,OverflowError,UnicodeError):raise Rejected('metadata_invalid')
    c=Cursor(raw[72+size:]);sequence=0;index=0;previous=None;end_time=0.;observations=[]
    def interval(i,start,dt,count=1):
        nonlocal index,previous,end_time
        require(i==index and count>0 and index+count<2**64,'clock_invalid')
        require(all(math.isfinite(v) for v in [start,dt]) and start>=0 and dt>0 and math.isfinite(start+dt) and start+dt>start,'clock_invalid')
        try:rules.time_tolerance(start,start,dt)
        except ValueError:raise Rejected('clock_invalid')
        if previous is None:require(start==0 and zero_ok(start),'clock_invalid')
        else:require(start>previous[0] and close(end_time,start,min(previous[1],dt)),'clock_invalid')
        index+=count;end_time=start+dt;previous=(start,dt)
    while c.pos<len(c.raw):
        require(len(c.raw)-c.pos>=16,'incomplete_stream')
        size,kind,flags,reserved,seq=c.unpack('<IBBHQ')
        require(size<=8388608 and flags==reserved==0 and seq==sequence and kind in (1,2,3),'framing_invalid');sequence+=1
        require(size<=len(c.raw)-c.pos,'incomplete_stream');p=Cursor(c.take(size))
        if kind==1:
            count,reserved=p.unpack('<II');require(1<=count<=128 and reserved==0,'framing_invalid')
            for _ in range(count):
                i,start,dt,rpm,crank,cycle,events,steps=p.unpack('<QdddddII')
                interval(i,start,dt)
                require(all(math.isfinite(v) for v in [rpm,crank,cycle]) and 0<=crank<2*rules.PI and 0<=cycle<4*rules.PI and events<=256,'sample_invalid')
                require((metadata['profile']=='standard' and steps==0) or (metadata['profile']=='detailed' and 1<=steps<=64),'sample_invalid')
                parent_nodes=nodes(p,metadata);parent_transfers=transfers(p,len(metadata['boundaries']),True)
                last_event=None;known={row['id'] for row in metadata['cylinders']}
                for _ in range(events):
                    cylinder,reserved,offset=p.unpack('<IId');key=(offset,cylinder)
                    require(cylinder in known and reserved==0 and math.isfinite(offset) and 0<=offset<dt and (last_event is None or key>last_event),'sample_invalid');last_event=key
                sub_transfers=[];sub_end=0.;last_dt=dt;last_offset=None
                for sub in range(steps):
                    offset,sub_dt=p.unpack('<dd')
                    require(all(math.isfinite(v) for v in [offset,sub_dt]) and offset>=0 and sub_dt>0 and math.isfinite(offset+sub_dt) and offset+sub_dt>offset,'clock_invalid')
                    require((sub==0 and offset==0 and zero_ok(offset)) or (sub>0 and offset>last_offset and close(sub_end,offset,min(dt,last_dt,sub_dt))),'clock_invalid')
                    require(offset+sub_dt<=dt or close(offset+sub_dt,dt,min(dt,sub_dt)),'clock_invalid')
                    last_nodes=nodes(p,metadata);sub_transfers.append(transfers(p,len(metadata['boundaries']),False));sub_end=offset+sub_dt;last_dt=sub_dt;last_offset=offset
                if steps:
                    require(close(sub_end,dt,min(dt,last_dt)),'clock_invalid');require(last_nodes==parent_nodes,'sample_invalid')
                    for j,t in enumerate(parent_transfers):require(rules.aggregate([row[j] for row in sub_transfers])==t,'sample_invalid')
                observations.append({'index':i,'time_hex':start.hex(),'dt_hex':dt.hex()})
        elif kind==2:
            require(size==32,'framing_invalid');i,count,start,dt=p.unpack('<QQdd');interval(i,start,dt,count)
        else:
            require(size==24,'framing_invalid');i,time,reason,reserved=p.unpack('<QdII')
            require(reason in (0,1,2) and reserved==0,'framing_invalid')
            require(i==index and math.isfinite(time) and ((previous is None and time==0 and zero_ok(time)) or (previous is not None and close(end_time,time,previous[1]))),'clock_invalid')
            p.done();c.done()
            require(reason!=2,'producer_error_end')
            return {'samples':observations,'next_index':index,'end_time_hex':time.hex(),'reason':reason}
        p.done()
    raise Rejected('incomplete_stream')
