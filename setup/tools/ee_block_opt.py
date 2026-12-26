"""Straight-line EE planning. A run never owns a delay slot or an exit."""
from typing import NamedTuple
from collections import Counter
import json

class Op(NamedTuple):
    index:int
    pc:int
    raw:int
    major:int
    funct:int
    rs:int
    rt:int
    rd:int
    sa:int
    imm16:int
    signed_imm:int
    kind:str
    reads:tuple
    writes:int
    width:int

WIDTH = {32:1,36:1,33:2,37:2,35:4,39:4,55:8,40:1,41:2,43:4,63:8}
def decode(pc, op, i, turbo=False):
    m,f,s,t,d,a,h = op>>26,op&63,op>>21&31,op>>16&31,op>>11&31,op>>6&31,op&65535
    k,r,w = 'barrier',(),0
    if m in WIDTH:
        if m in (40,41,43,63):
            k,r = 'store',(s,t)
        elif t and t != s:
            k,r,w = 'load',(s,),t
    elif turbo and m==28 and f in (9,41) and a in (14,18,19):
        k,r,w = 'packed',(s,t),d
    elif turbo and m in (10,11):
        k,r,w = 'int',(s,),t
    elif m in (9,12,13,14,25) or (m==15 and not s):
        k,r,w = 'int',(s,),t
    elif m==0:
        if turbo and f in (56,58,59,60,62,63) and not s:
            k,r,w = 'int',(t,),d
        elif turbo and f in (20,22,23) and not a:
            k,r,w = 'int',(s,t),d
        elif f in (0,2,3) and not s:
            k,r,w = 'int',(t,),d
        elif not a and f in (4,6,7,33,35,36,37,38,39,42,43,45,47):
            k,r,w = 'int',(s,t),d
    return Op(i,pc,op,m,f,s,t,d,a,h,(h^32768)-32768,k,r,w,WIDTH.get(m,0))

def pair(x,y):
    return x.major==15 and x.rt and y.major in (13,9) and x.rt==y.rs==y.rt

def expr(x,get):
    a,b = get(x.rs),get(x.rt)
    m,f,h = x.major,x.funct,x.imm16
    if m==15: return f'sx32({h<<16:#x}u32)'
    if m==10: return f'(({a} as i64) < {x.signed_imm}i64) as u64'
    if m==11: return f'({a} < {x.signed_imm&0xffffffffffffffff:#x}u64) as u64'
    if m==9: return f'sx32(({a} as u32).wrapping_add({x.signed_imm&0xffffffff:#x}u32))'
    if m==25: return f'{a}.wrapping_add({x.signed_imm&0xffffffffffffffff:#x}u64)'
    if m: return f'{a} { {12:"&",13:"|",14:"^"}[m]} {h:#x}u64'
    if f in (20,22,23,56,58,59,60,62,63):
        count = f'({a} & 63)' if f<56 else str(x.sa+(32 if f>=60 else 0))
        if f in (23,59,63): return f'(({b} as i64) >> {count}) as u64'
        sign = '<<' if f in (20,56,60) else '>>'
        return f'{b} {sign} {count}'
    if f<8:
        n = str(x.sa) if f<4 else f'({a} & 31)'
        if f in (3,7): return f'sx32((({b} as i32) >> {n}) as u32)'
        sign = '<<' if f in (0,4) else '>>'
        return f'sx32(({b} as u32) {sign} {n})'
    if f in (33,35,45,47):
        fn = 'wrapping_add' if f in (33,45) else 'wrapping_sub'
        return f'sx32(({a} as u32).{fn}({b} as u32))' if f<40 else f'{a}.{fn}({b})'
    if f==42: return f'(({a} as i64) < ({b} as i64)) as u64'
    if f==43: return f'({a} < {b}) as u64'
    if f==39: return f'!({a} | {b})'
    return f'{a} { {36:"&",37:"|",38:"^"}[f]} {b}'

def emit_locals(run):
    regs,defs = {},[]
    def get(r): return regs.get(r,f'c.g({r})' if r else '0u64')
    saved = False
    for i,x in enumerate(run):
        if not x.writes: continue
        deps = [regs[r] for r in x.reads if r in regs]
        saved |= bool(deps) or x.writes in regs
        if i and pair(run[i-1],x):
            v = (run[i-1].imm16<<16)+(x.imm16 if x.major==13 else x.signed_imm)
            val,deps = f'sx32({v&0xffffffff:#x}u32)',[]
        else:
            val = expr(x,get)
        name = f'eev_{len(defs)}'
        defs.append((name,val,deps))
        regs[x.writes] = name
    if not saved: return ''
    live,lines = set(regs.values()),[]
    for name,val,deps in reversed(defs):
        if name in live:
            lines.append(f'let {name}:u64={val};')
            live.update(deps)
    return '{ '+ ' '.join(reversed(lines))+' '+ ' '.join(f'c.s({r},{v});' for r,v in regs.items())+' }'

def emit_memory(run,original):
    lo = min(x.signed_imm for x in run)
    n = max(x.signed_imm+x.width for x in run)-lo
    store = run[0].kind=='store'
    method = 'get_mut' if store else 'get'
    base = run[0].rs
    lines = ['{',f'let ea=(c.g({base}) as u32).wrapping_add({lo&0xffffffff:#x}u32);']
    if store:
        for i,x in enumerate(run):
            lines.append(f'let ev{i}=(c.g({x.rt}) as u{x.width*8}).to_le_bytes();')
    # Both ranges are bounded below 2^25 before host addition.
    lines += [f'let es=ea.wrapping_sub(0x70000000u32);',
              f'let eb=if ea<={33554432-n} {{let j=ea as usize;c.mem.ram.{method}(j..j+{n})}}',
              f'else if es<={16384-n} {{let j=es as usize;c.mem.spr.{method}(j..j+{n})}} else {{None}};',
              'if let Some(eb)=eb {']
    for i,x in enumerate(run):
        j = x.signed_imm-lo
        part = f'eb[{j}..{j+x.width}]'
        if store:
            lines.append(f'{part}.copy_from_slice(&ev{i});')
        else:
            ty = ('i' if x.major in (32,33,35) else 'u')+str(x.width*8)
            lines.append(f'let ev{i}={ty}::from_le_bytes({part}.try_into().unwrap()) as u64;')
    if not store:
        lines.extend(f'c.s({x.rt},ev{i});' for i,x in enumerate(run))
    lines.append('} else {')
    lines.extend(original(x.index) for x in run)
    return ' '.join(lines)+' } }'

def packed(x):
    """Only the six total, side-effect-free q writes from Cpu::mmi2/mmi3.
    Preserve the whole u128. Never lower through c.s, including for self copies."""
    if not x.rd: return ''
    a,b=f'c.r[{x.rs}]',f'c.r[{x.rt}]'
    if x.sa==14:
        if x.funct==9:
            v=f'({b} as u64 as u128) | ({a} << 64)'
        else:
            v=f'({a} >> 64) | ({b} & !18446744073709551615u128)'
    elif x.funct==9:
        v=f'{a} & {b}' if x.sa==18 else f'{a} ^ {b}'
    else:
        v=f'{a} | {b}' if x.sa==18 else f'!({a} | {b})'
    return f'c.q({x.rd}, {v});'

def plan(seq,blocked,options,stats=None):
    turbo=options=='turbo'
    if turbo: options='all'
    ops = [decode(p,o,i,turbo) for i,(p,o) in enumerate(seq)]
    i = 0
    while i<len(ops):
        x = ops[i]
        mem = x.kind in ('load','store')
        if x.pc in blocked or x.kind=='barrier' or options not in ('all','memory' if mem else 'locals'):
            if stats is not None: stats['blocked' if x.pc in blocked else 'unsupported']+=1
            i+=1
            continue
        if x.kind=='packed':
            yield [x],packed(x)
            i+=1
            continue
        limit = 8 if mem else (24 if turbo else 12)
        lo,hi = x.signed_imm,x.signed_imm+x.width
        j=i+1
        while j<min(len(ops),i+limit):
            y=ops[j]
            if y.pc in blocked or y.kind!=x.kind or y.pc!=ops[j-1].pc+4: break
            if mem:
                lo,hi=min(lo,y.signed_imm),max(hi,y.signed_imm+y.width)
                if y.rs!=x.rs or hi-lo>128: break
            j+=1
        if stats is not None: stats['candidates']+=1
        run=ops[i:j]
        if len(run)>=3 or (len(run)==2 and (pair(*run) or (turbo and not mem))):
            body=None if mem else emit_locals(run)
            if body!='':
                yield run,body
                i=j
                continue
            if stats is not None: stats['no_saving']+=1
        elif stats is not None: stats['short']+=1
        i+=1

def replacements(seq,blocked,options,direct,original,stats):
    if not direct:
        if options=='memory': return {}
        options='locals'
    result={}
    for run,body in plan(seq,blocked,options,stats):
        if body is None: body=emit_memory(run,original)
        if stats is not None:
            stats[run[0].kind]+=1
            stats['covered']+=len(run)
            stats['bytes']+=len(body)
        for x in run: result[x.index]=''
        result[run[0].index]=body
    return result

