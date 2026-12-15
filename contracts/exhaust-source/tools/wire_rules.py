"""Small executable rule examples, not a binary codec. Binary64 arithmetic required."""
import math

PI=float.fromhex("0x1.921fb54442eeap+1")

def time_tolerance(a,b,h):
    if not all(math.isfinite(x) for x in (a,b,h)) or h<=0:raise ValueError('Invalid time inputs')
    epsilon=float.fromhex('0x1p-52')
    relative=(8.0*epsilon)*max(abs(a),abs(b))
    cap=h/1024.0
    if not math.isfinite(cap) or cap<=0:raise ValueError('Unsupported clock resolution')
    return min(max(1e-12,relative),cap)

def contiguous(start,dt,next_start,next_dt):
    if not all(math.isfinite(x) for x in (start,dt,next_start,next_dt)):return False
    end=start+dt
    return (start>=0 and dt>0 and next_dt>0 and math.isfinite(end) and end>start
            and next_start>start and abs(end-next_start)<=time_tolerance(end,next_start,min(dt,next_dt)))

def aggregate(transfers):
    # Tuples (forward,reverse,flags), already individually validated by decoder.
    f=r=0.0;reasons=0;overflow=False
    if not transfers:raise ValueError('At least one contributing substep required')
    for forward,reverse,flags in transfers:
        if flags != 1:reasons|=flags
        else:
            f+=forward;r+=reverse
            overflow |= not math.isfinite(f) or not math.isfinite(r)
    if reasons:return (0.0,0.0,reasons|16)
    if overflow:return (0.0,0.0,4)
    return (f,r,1)

def phases(theta,omega):
    if not math.isfinite(theta) or not math.isfinite(omega):raise ValueError('Nonfinite engine scalar')
    def wrap(x,p):
        r=math.fmod(x,p)
        if r<0:r+=p
        return 0.0 if r==0 or r>=p else r
    rpm=-omega*(60/(2*PI))
    if not math.isfinite(rpm):raise ValueError('RPM overflow')
    return wrap(-theta,2*PI),wrap(-theta,4*PI),rpm


def terminal_gap(first_index,first_time,stop_index,stop_time):
    if not (type(first_index) is int and type(stop_index) is int and 0<=first_index<=stop_index<2**64):raise ValueError('Invalid stop index')
    if not all(math.isfinite(t) and t>=0 for t in (first_time,stop_time)):raise ValueError('Invalid stop time')
    count=stop_index-first_index
    if count==0:
        if first_time!=stop_time:raise ValueError('Zero count with elapsed time')
        return None
    duration=stop_time-first_time
    if not math.isfinite(duration) or duration<=0:raise ValueError('Nonpositive gap duration')
    time_tolerance(first_time,stop_time,duration)
    return (first_index,count,first_time,duration)

def node_fields(values,flags):
    if len(values)!=7 or len(flags)!=5:raise ValueError('Node shape')
    if any(v==0 and math.copysign(1,v)<0 for v in values):raise ValueError('Noncanonical zero')
    groups=[values[:1],values[1:2],values[2:3],values[3:4],values[4:]]
    for i,(group,status) in enumerate(zip(groups,flags)):
        if status==32:
            if i!=4 or flags[3]!=1 or values[3]!=0:raise ValueError('Invalid empty composition')
        elif status==1:
            if not all(math.isfinite(v) for v in group):raise ValueError('Nonfinite valid field')
            if i<4 and (group[0]<0 or (i==2 and group[0]==0)):raise ValueError('Field domain')
            if i==4 and (flags[3]!=1 or values[3]<=0 or any(v<0 or v>1 for v in group) or abs(((group[0]+group[1])+group[2])-1.0)>1e-9):raise ValueError('Composition domain')
            continue
        elif status==0 or status & ~14 or status & 1:raise ValueError('Invalid field status')
        if any(v!=0 or math.copysign(1,v)<0 for v in group):raise ValueError('Noncanonical placeholder')
    if flags[3]==1 and values[3]==0 and flags[4]!=32:raise ValueError('Empty composition status')
    return True
