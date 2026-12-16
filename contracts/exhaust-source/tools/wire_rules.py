"""Small executable rule examples, not a binary codec. Binary64 arithmetic required."""
import math

# Option C nearest IEEE-754 binary64 PI (replaces legacy 0x1.921fb54442eeap+1).
PI=float.fromhex("0x1.921fb54442d18p+1")

def time_tolerance(a,b,h):
    if not all(math.isfinite(x) for x in (a,b,h)) or h<=0:raise ValueError('Invalid time inputs')
    return min(max(1e-12,8*2**-52*max(abs(a),abs(b))),h/1024)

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
