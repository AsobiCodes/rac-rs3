struct Tile { @builtin(position) pos:vec4f, @location(0) @interpolate(flat) index:u32 }
@vertex fn object(@builtin(vertex_index) v:u32,@builtin(instance_index) index:u32)->Tile{
 let pt=g.bodies[index].pos;
 let side=array<vec2f,6>(vec2f(-1.,-1.),vec2f(1.,-1.),vec2f(-1.,1.),vec2f(-1.,1.),vec2f(1.,-1.),vec2f(1.,1.))[v];
 let xy=(pt.xy+side*(pt.z+21.)-vec2f(640.,360.))*unit()*2./g.wh.xy;
 return Tile(vec4f(xy.x,-xy.y,0.,1.),index);
}
fn n3(v:vec3f)->f32{
 let i=floor(v.z);
 return mix(noise(v.xy+i*23.4),noise(v.xy+(i+1.)*23.4),smoothstep(0.,1.,fract(v.z)));
}
fn fb(p:vec3f)->f32{
 return 0.46*n3(p)+0.25*n3(p.yzx*2.15)+0.155*n3(p.zxy*4.44)+0.087*n3(p*9.85)+0.048*n3(p*21.5);
}
fn planet(b:Body,n:vec3f,l:vec3f)->vec3f{
 let seed=b.land.w;
 let turn=rotate(n.xz,g.clock.x*0.115+seed*3.1);
 let p=vec3f(turn.x,n.y,turn.y)+seed*0.913;
 let terrain=fb(p*(2.5+fract(seed*0.38)*2.1)+n3(p*4.1)*0.43);
 let fine=n3(p*62.);
 let biome=b.flags.z;
 let coast=smoothstep(0.44,0.53,terrain+select(0.,-0.085,biome==4.));
 var c=mix(b.sea.rgb,b.land.rgb,coast)*(0.55+terrain*0.87+fine*0.21);
 let day=dot(n,l);
 let detail=fb(p*8.6);
 if biome==1.{
    let ridges=sin(p.y*86.+detail*24.+terrain*34.);
    c*=0.94+0.09*ridges+0.11*fine;
    c+=b.land.rgb*smoothstep(0.53,0.68,detail)*0.34;
 }
 if biome==3.{
    c=mix(c,vec3f(0.055,0.29,0.112),smoothstep(0.48,0.62,detail)*coast);
 }
 if biome==4.{c+=vec3f(0.06,0.43,0.53)*exp(-abs(terrain-0.55)*38.);}
 let grid=abs(fract(p*18.)-0.5);
 let city=select(0.,exp(-min(grid.x,min(grid.y,grid.z))*25.)*smoothstep(0.26,0.65,detail),biome==2.);
 c+=vec3f(0.29,0.24,0.21)*city;
 let glint=pow(saturate(dot(n,normalize(l+vec3f(0.,0.,1.)))),36.);
 if b.sea.w==1. || b.sea.w==4.{
    let spots=abs(n3(p*8.6)-0.25);
    c*=0.59+fine*0.59+0.37*exp(-spots*54.);
 }else{
    let orbit=rotate(n.xz,g.clock.x*0.164+seed);
    let storm=vec3f(orbit.x,n.y,orbit.y);
    let cover=fb(storm*vec3f(3.2,6.,3.2)+terrain*2.4+seed);
    c=mix(c,vec3f(0.97,0.95,0.92),smoothstep(0.54,0.72,cover)*select(0.76,0.28,biome==1.));
    c+=vec3f(0.58,0.92,1.)*glint*(1.-coast)*0.53;
 }
 let haze=pow(1.-n.z,2.1);
 let lights=smoothstep(0.77,0.93,fine)*coast*(1.-smoothstep(-0.49,0.05,day));
 return c*(0.16+0.88*smoothstep(-0.28,1.,day))+b.air.rgb*(haze*1.07+0.065)+gold*(lights*0.42+city*0.69*(1.-smoothstep(0.,0.4,day)));
}
fn box(p:vec3f,r:vec3f)->f32{let d=abs(p)-r;return length(max(d,vec3f(0.)))+min(max(d.x,max(d.y,d.z)),0.);}
fn hull(v:vec3f,ship:bool)->f32{
 let a=vec3f(abs(v.x),v.y,v.z);
 if ship{
    let wing=box(a-vec3f(0.39,0.,-0.18+0.43*a.x),vec3f(0.42,0.052,0.17));
    let pod=length((a-vec3f(0.64,0.02,0.11))*vec3f(1.,1.,0.35))-0.159;
    let nose=length(v*vec3f(0.92,1.05,0.28))-0.241;
    let fin=box(a-vec3f(0.60,0.195,0.23),vec3f(0.038,0.17,0.15));
    return min(min(wing,pod),min(nose,fin));
 }
 let r=length(v.xz);
 let ring=length(vec2f(r-0.75,v.y))-0.108;
 let node=max(abs(v.y)-0.51,r-0.17);
 let mast=max(abs(v.y-0.48)-0.22,r-0.044);
 let beacon=length(v-vec3f(0.,0.70,0.))-0.052;
 let bay=length(vec2f(r-0.32,v.y+0.19))-0.055;
 let towers=box(vec3f(min(abs(v.x),abs(v.z)),v.y-0.055,max(abs(v.x),abs(v.z))-0.74),vec3f(0.089,0.14,0.092));
 let spokes=box(vec3f(min(abs(v.x),abs(v.z)),v.y,max(abs(v.x),abs(v.z))),vec3f(0.042,0.038,0.76));
 let docks=max(abs(v.y-0.17)-0.075,r-0.34);
 return min(min(min(node,ring),min(spokes,docks)),min(min(mast,beacon),min(bay,towers)));
}
fn station(b:Body,p:vec2f,l:vec3f)->vec4f{
 let ship=b.sea.w==3.;
 let a=select(0.92,-0.98,ship)+sin(g.clock.x*0.47)*0.44;
 let pitch=rotate(vec2f(p.y,1.3),-0.60);
 let q=rotate(vec2f(p.x,pitch.y),a);
 var o=vec3f(q.x,pitch.x,q.y);
 let z=rotate(vec2f(0.,-1.),-0.60);
 let x=rotate(vec2f(0.,z.y),a);
 let ray=vec3f(x.x,z.x,x.y);
 for(var i=0;i<36;i++){
    let d=hull(o,ship);
    if d<0.003{
        let e=vec2f(0.003,0.);
        let n=normalize(vec3f(hull(o+e.xyy,ship),hull(o+e.yxy,ship),hull(o+e.yyx,ship))-d);
        let sun=normalize(vec3f(-0.37,0.84,-0.61)-ray*0.53+0.26*l);
        let spec=pow(saturate(dot(n,normalize(sun-ray))),17.);
        let stripe=select(abs(o.y)>0.073,abs(o.x)>0.52 && abs(o.z)<0.24,ship);
        var c=mix(b.sea.rgb,b.land.rgb,select(0.3,1.,stripe))*(0.39+0.82*saturate(dot(n,sun)))+spec*0.72;
        let lamps=select(abs(o.y)<0.043 && fract(atan2(o.z,o.x+0.0001)*4.7)>0.31,abs(o.z)>0.45 && abs(o.x)>0.49,ship);
        if !ship{
           if abs(o.y-0.35)<0.038 || abs(o.y+0.079)<0.039{c*=0.23;}
           if o.y>0.652{c+=vec3f(1.,0.08,0.01);}
           if length(o.xz)>0.42 && abs(o.y)>0.11{c=mix(c,vec3f(0.54,0.71,0.89),0.71);}
           if o.y>0.24 && o.y<0.44 && fract(atan2(o.z,o.x+0.001)*2.5)>0.72{c+=ice*0.65;}
        }else{
           if abs(o.z+0.19)<0.042 || abs(o.z-0.36)<0.055{c*=0.3;}
           if abs(o.x)<0.16 && o.z< -0.2 && o.y>0.11{c=mix(c,ice,0.69);}
        }
        if lamps{c+=ice;}
        return vec4f(c,1.);
    }
    o+=d*ray;
    if dot(o,ray)>1.2{break;}
 }
 return vec4f(0.);
}
@group(0) @binding(4) var turntables:texture_2d<f32>;
// Resolve the premultiplied MSAA samples in linear coverage. Extra taps keep the
// smaller, unselected silhouettes readable, including very thin masts and wings.
fn craft(b:Body,p:vec2f)->vec4f{
    let uv=(p*vec2f(0.5,-0.5)+vec2f(b.flags.w-0.5,0.5))/vec2f(3.,1.);
    let delta=vec2f(0.25)/(max(b.pos.z*unit(),1.)*vec2f(6.,2.));
    var total=vec4f(0.);
    for(var x=-1;x<=1;x++){
        for(var y=-1;y<=1;y++){
            total+=textureSampleLevel(turntables,filt,uv+vec2f(f32(x),f32(y))*delta,0.);
        }
    }
    let raw=total/9.;
    let rgb=raw.rgb/max(raw.a,0.001);
    let far=1.-smoothstep(28.,67.,b.pos.z);
    let lifted=mix(rgb,sqrt(max(rgb,vec3f(0.))),0.62*far);
    return vec4f(lifted,saturate(raw.a*(1.+0.26*far)));
}
fn disc(input:Tile)->vec4f{
 let b=g.bodies[input.index];
 let v=pixel(input.pos.xy)-b.pos.xy;
 let r=b.pos.z;
 let d=length(v);
 let turn=atan2(v.x,-v.y+0.00001);
 let focus=b.air.w;
 let selected=b.flags.x>0.;
 let local=b.flags.y>0.;
 let ink=mix(select(ice,vec3f(0.93,1.,0.99),local),gold,focus);
 let band=abs(d-r-6.-focus*2.);
 let arc=0.48+0.52*focus;
 let gap=select(1.,smoothstep(-0.05,0.01,0.12+g.clock.z-abs(turn)*0.3183),selected);
 let line=arc*(1.-smoothstep(0.34,1.32+focus,band))*gap;
 let tick=select(0.,1.,selected && abs(d-r-13.)<1.6 && abs(sin(turn*2.))<0.18);
 let home=select(0.,1.,local && abs(v.x)+abs(v.y+r+14.)<6.);
 let glow=exp(-0.29*band)*arc*0.62;
 let edge=exp(-abs(d-r)*0.27);
 var c=ink*(0.45+line+tick+home)+b.air.rgb*edge;
 var alpha=saturate(line+glow+tick+home+edge*0.45);
 let l=normalize(vec3f((core()-b.pos.xy)*vec2f(1.,-1.),128.));
 if d<r+1.{
    let p=v*vec2f(1.,-1.)/r;
    let n=vec3f(p,sqrt(max(0.,1.-dot(p,p))));
    if b.sea.w==2. || b.sea.w==3.{
        var model=vec4f(0.);
        if b.flags.w>0.{model=craft(b,p);}else{model=station(b,p,l);}
        c=mix(vec3f(0.012,0.043,0.09),model.rgb,model.a);
        alpha=max(model.a,0.89*(1.-smoothstep(r-1.,r+1.,d)));
    }else{
        let lit=planet(b,n,l);
        c=mix(c,lit,1.-smoothstep(r-0.6,r+0.6,d));
        alpha=max(alpha,1.-smoothstep(r-0.45,r+0.55,d));
    }
 }
 return vec4f(c,alpha);
}
@fragment fn shade(input:Tile)->@location(0) vec4f{
 let v=disc(input);
 return color(v.rgb,v.a*g.clock.y);
}
