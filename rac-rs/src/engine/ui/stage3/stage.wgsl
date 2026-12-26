// The model layer stores premultiplied samples. Resolve to straight alpha only at the blend boundary.
struct Frame {
    screen: vec4f, clip: vec4f, lens: vec4f, motion: vec4f,
    background: vec4f, haze: vec4f, rim: vec4f, spark: vec4f,
    steel: vec4f, panel: vec4f, key: vec4f, fill: vec4f,
    light: vec4f, rings: vec4f, appearance: vec4f,
}
@group(0) @binding(0) var<uniform> f: Frame;
@group(1) @binding(0) var page: texture_2d<f32>;
@group(1) @binding(1) var linear_sampler: sampler;

fn colour(rgb: vec3f, alpha: f32) -> vec4f {
    let c = max(rgb, vec3f(0.));
    let linear = select(pow((c+0.055)/1.055,vec3f(2.4)),c/12.92,c<=vec3f(0.04045));
    return vec4f(select(c, linear, f.motion.w>0.5), saturate(alpha));
}
fn ndc(px: vec2f) -> vec2f {
    return (px/f.screen.xy-0.5)*vec2f(2.,-2.);
}
fn quad(i:u32) -> vec2f {
    return array<vec2f,6>(vec2f(-1,-1),vec2f(1,-1),vec2f(-1,1),vec2f(-1,1),vec2f(1,-1),vec2f(1,1))[i];
}
@vertex fn background(@builtin(vertex_index) i:u32) -> @builtin(position) vec4f {
    return vec4f(vec2f(f32((i<<1u)&2u),f32(i&2u))*2.-1.,0.,1.);
}
// Intersect perspective rays with the top and curved wall of a solid cylinder.
// Coordinates are normalized by the platform radius, so the bevels and lamps scale together.
fn floor_point(p:vec2f, height:f32) -> vec2f {
    let inv = height/max(0.001,p.y);
    return vec2f(p.x*inv,f.lens.w*(1.-inv))/f.haze.w;
}
fn band(dist:f32, width:f32, aa:f32) -> f32 {
    return 1.-smoothstep(width-aa,width+aa,abs(dist));
}
@fragment fn capture(@builtin(position) pos:vec4f) -> @location(0) vec4f {
    if f.appearance.x==4. {return vec4f(textureSampleLevel(page,linear_sampler,pos.xy/768.,0.).rgb,1.);}
    var rgb=vec3f(0.);
    for(var i=0;i<32;i++){
        let a=f32(i)*2.399963;
        let delta=vec2f(cos(a),sin(a))*sqrt(f32(i)+0.4)*vec2f(0.003,0.005);
        rgb+=textureSampleLevel(page,linear_sampler,pos.xy/128.+delta,0.).rgb;
    }
    return vec4f(rgb/32.,1.);
}

fn backdrop(t:vec2f,p:vec2f,halo:f32) -> vec3f {
    let time=f.screen.z;
    let v=(t-0.5)*vec2f(f.screen.x/f.screen.y,1.);
    let u=v.x+0.29*v.y+0.04*sin(time*0.19);
    let shafts=pow(abs(cos(u*11.+0.7)),18.)*0.7 + pow(abs(cos(u*19.-0.3)),28.)*0.3;
    let fog=vec3f(0.13,0.055,0.23)*exp(-dot(v-vec2f(0.32,0.18),v-vec2f(0.32,0.18))*6.)
        +vec3f(0.01,0.19,0.21)*exp(-dot(v+vec2f(0.32,-0.27),v+vec2f(0.32,-0.27))*8.);
    let grid=v*7.+vec2f(0.08*sin(time*0.12),0.05*cos(time*0.16));
    let cell=vec2f(1.,1.732);
    let a=(fract(grid/cell)-0.5)*cell;
    let b=(fract(grid/cell+0.5)-0.5)*cell;
    let h=abs(select(a,b,dot(b,b)<dot(a,a)));
    let hex=band(max(h.x,dot(h,vec2f(0.5,0.866)))-0.487,0.002,0.006);
    var world=vec3f(0.);
    if textureDimensions(page).x>1u {
        for(var i=0;i<12;i++){
            let phi=f32(i)*2.4;
            world+=textureSampleLevel(page,linear_sampler,t+vec2f(cos(phi),sin(phi))*0.004*sqrt(f32(i)),0.).rgb;
        }
        world*=0.021;
    }
    let veil=f.rim.rgb*(0.11*shafts*(1.-t.y)*exp(-2.*v.x*v.x)+0.064*hex*smoothstep(0.1,0.8,cos(14.*u+7.*v.y)));
    return f.background.rgb+world+f.haze.rgb*halo*0.84+fog+veil;
}

fn preview_uv(px:vec2f)->vec2f{
    let s=min(f.screen.x/1280.,f.screen.y/720.);
    let d=(px-round(0.5*(f.screen.xy-vec2f(1280.,720.)*s)))/s;
    let tilt=(d.y-360.)*f.appearance.y*clamp((abs(d.x-640.)-160.)/400.,0.,1.);
    return (d-vec2f(792.,402.+tilt))/vec2f(367.,146.);
}
@fragment fn floor_light(@builtin(position) pos:vec4f) -> @location(0) vec4f {
    let p = (pos.xy-f.lens.xy)/f.lens.z;
    let q = floor_point(p,f.background.w);
    let r = length(q);
    let aa = clamp(0.55*fwidth(r),0.0007,0.12);
    let angle = atan2(q.y,q.x+0.00001);
    let phase = (angle/6.2831853+0.5)*f.rings.w;
    let halo = exp(-dot(p,p)*0.45);
    let t = pos.xy / f.screen.xy;
    let rim = min(t,vec2f(1.)-t)*f.screen.xy;
    let unit = min(f.screen.x/1280.,f.screen.y/720.);
    if f.appearance.x == 2. { return wheel(pos.xy,unit); }
    if f.appearance.x == 3. { return vec4f(0.); }
    if rim.x+rim.y < 38.*unit { return colour(f.background.rgb,0.6); }
    let base=backdrop(t,p,halo);
    if f.appearance.x==4. {
        let u=preview_uv(pos.xy);
        if all(u>=vec2f(0.)) && all(u<=vec2f(1.)){
            let dist=min(u,1.-u)*vec2f(367.,146.);
            let photo=textureSampleLevel(page,linear_sampler,vec2f(u.x,0.16+u.y*0.68),0.);
            return mix(colour(f.rim.rgb,1.),vec4f(photo.rgb,1.),smoothstep(0.4,1.7,min(dist.x,dist.y)));
        }
        return colour(base*0.87,0.99);
    }
    if f.appearance.x == 0. { return colour(base*0.89,0.98); }
    // Project the curved outer lip below the top face.
    let a = p.x*p.x+f.lens.w*f.lens.w;
    let b = f.lens.w*f.lens.w;
    let disc = b*b-a*(b-f.haze.w*f.haze.w);
    let ray = (b-sqrt(max(0.,disc)))/a;
    let vertical = (p.y*ray-f.background.w)/max(0.001,f.rim.w);
    let wall = select(0.,1.,vertical>0. && vertical<1. && disc>=0.);
    let side_phase = atan2(f.lens.w*(1.-ray),p.x*ray+0.00001)*f.rings.w/3.141593;
    let side = f.steel.rgb*(0.14+0.52*band(vertical-0.12,0.08,0.06)+0.26*band(vertical-0.9,0.04,0.05))
        + f.rim.rgb*band(vertical-0.46,0.065,0.06)*step(0.09,fract(side_phase));
    let pool = exp(-3.*abs(r-0.7));
    let under = mix(base+f.rim.rgb*pool*0.14,side,wall);
    let lamps = band(r-f.rings.z,0.015,aa)*step(0.055,fract(phase))
        + band(r-f.rings.y,0.006,aa)*step(0.18,fract(phase+f.screen.z*0.07))
        + band(r-f.rings.x,0.004,aa) + band(r-0.97,0.004,aa);
    let bevel = band(r-0.957,0.023,aa)*(0.5+0.3*cos(4.*angle))*step(0.045,fract(phase*2.));
    let tick = band(r-0.82,0.009,aa)*step(0.69,fract(phase*11.));
    let face = f.background.rgb+f.haze.rgb*pool*0.59+f.steel.rgb*bevel
        + f.rim.rgb*(lamps+0.52*tick+0.55*exp(-abs(r-f.rings.z)*42.)+0.21*exp(-abs(r-f.rings.x)*20.));
    let contact = 1.-0.84*exp(-dot(q*vec2f(2.4,3.8),q*vec2f(2.4,3.8)));
    let grooves=band(r-0.665,0.009,aa)+0.6*band(r-0.79,0.007,aa)+band(r-0.94,0.005,aa);
    let rails=band(r-0.86,0.009,aa)*step(0.25,fract(phase*3.+f.screen.z*0.09))
        +band(r-0.724,0.011,aa)*step(0.78,fract(phase*6.));
    let inlay=f.steel.rgb*grooves*0.54+f.rim.rgb*(0.83*rails+0.17*exp(-abs(r-0.87)*35.));
    let lit_face = (face+inlay+f.haze.rgb*0.53*exp(-r*r*2.7))*contact + f.rim.rgb*0.26*exp(-abs(r-f.rings.z)*15.);
    return colour(mix(under,lit_face,1.-smoothstep(1.-aa,1.+aa,r)),0.98);
}

struct Spark {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
    @location(1) tint: vec4f,
}
fn noise(x:f32) -> f32 {
    let v = fract(x*0.1031);
    let w = v*(v+33.33);
    return fract(w*(w+w));
}
@vertex fn particle(@builtin(vertex_index) i:u32, @builtin(instance_index) index:u32) -> Spark {
    let seed = f32(index)+1.;
    let z = noise(seed+23.4);
    let t = f.screen.z;
    let age = fract(noise(seed+13.8)+t*(0.014+0.035*z));
    let coord = vec2f(noise(seed)+0.011*sin(t*0.6+seed),0.83*(1.-age));
    let uv = quad(i);
    let blur=step(0.84,noise(seed+47.));
    let px = f.clip.xy+coord*f.clip.zw + uv*f.lens.z*f.spark.w*(0.65+z*3.)*(1.+blur*1.65);
    let tint = mix(f.rim.rgb,f.spark.rgb,step(0.86,noise(seed+71.)));
    return Spark(vec4f(ndc(px),0.,1.), uv, vec4f(tint,(0.42+0.58*z)*(1.-0.59*blur)*sin(age*3.141593)));
}
@fragment fn dust(v:Spark) -> @location(0) vec4f {
    let d = dot(v.uv,v.uv);
    return colour(v.tint.rgb, v.tint.a*(exp(-d*55.)+0.46*exp(-d*4.5)));
}

struct Surface {
    @builtin(position) pos: vec4f,
    @location(0) normal: vec3f,
    @location(1) uv: vec2f,
    @location(2) tint: vec4f,
    @location(3) eye: vec3f,
    @location(4) @interpolate(flat) mirror: u32,
}
fn rotate(v:vec3f) -> vec3f {
    let c = cos(f.motion.xy);
    let s = sin(f.motion.xy);
    let a = vec3f(v.x*c.x+v.z*s.x,v.y,v.z*c.x-v.x*s.x);
    return vec3f(a.x,a.y*c.y-a.z*s.y,a.y*s.y+a.z*c.y);
}
@vertex fn model(@location(0) p:vec3f,@location(1) n:vec3f,@location(2) uv:vec2f,@location(3) tint:vec4f,
                 @builtin(instance_index) instance:u32) -> Surface {
    let scale = abs(f.appearance.w)*(0.90+0.10*f.screen.w);
    let lift = select(0.,-f.background.w*0.1*(1.-f.screen.w),f.appearance.w<0.);
    let a = rotate(p)*scale+vec3f(f.motion.z,lift,0.);
    let w = 1.-a.z/f.lens.w;
    let pixel = vec2f(a.x,a.y)/1.30;
    return Surface(vec4f(pixel,(0.5-0.23*a.z)*w,w),rotate(n),uv,tint,vec3f(0.,0.,f.lens.w)-a,0u);
}
@fragment fn resolve(@builtin(position) pos:vec4f) -> @location(0) vec4f {
    let p=(pos.xy-f.lens.xy)/f.lens.z;
    if max(abs(p.x),abs(p.y))>1.55 {discard;}
    let uv=0.5+p/2.6;
    let delta=vec2f(0.24,0.24)/(2.6*f.lens.z);
    let skew=delta*vec2f(-1.,1.);
    let a=0.25*(textureSampleLevel(page,linear_sampler,uv+delta,0.)+textureSampleLevel(page,linear_sampler,uv-delta,0.)
               +textureSampleLevel(page,linear_sampler,uv+skew,0.)+textureSampleLevel(page,linear_sampler,uv-skew,0.));
    var image=a;
    let floorY=f.background.w;
    let y=p.y-floorY;
    if f.appearance.x!=2. && y > -0.07 && y < 0.28 && abs(p.x)<1.17 {
        let q=floor_point(p,floorY);
        let fade=(1.-smoothstep(0.35,0.79,length(q)))*smoothstep(-0.07,0.025,y);
        let center=vec2f(p.x,floorY-y*6.2)/2.6+0.5;
        var mirror_sum=vec4f(0.);
        for(var i=0;i<32;i++) {
            let phi=f32(i)*2.4;
            let d=vec2f(cos(phi),sin(phi))*sqrt(f32(i))*vec2f(0.008,0.026)*(0.79+y*3.);
            mirror_sum+=textureSampleLevel(page,linear_sampler,center+d,0.);
        }
        image+=mirror_sum*(fade*f.steel.w/32.)*(1.-a.a);
    }
    return vec4f(image.rgb/max(image.a,0.0001),image.a);
}
// Reflected studio softboxes, dark horizon and blue floor bounce. The generated
// material selector never enters the game-model or the studio garment path.
fn display_finish(v:Surface)->vec4f{
    let n=normalize(v.normal);
    let eye=normalize(v.eye);
    let r=reflect(-eye,n);
    let material=round(v.uv.y);
    let gold=material==1.;
    let rubber=material==4.;
    let base=v.tint.rgb;
    let l=normalize(f.light.rgb);
    let fresnel=pow(1.-saturate(dot(eye,n)),4.);
    let sky=smoothstep(-0.41,0.8,r.y);
    let lightbox=exp(-pow(abs((r.x+0.57)*4.6),2.))*smoothstep(-0.75,0.11,r.y);
    let window=exp(-pow(abs((r.x-0.52)*6.),2.))*smoothstep(-0.5,0.65,r.y);
    let overhead=exp(-pow(abs((r.y-0.66)*5.5),2.));
    let floor_glow=exp(-pow(abs((r.y+0.63)*7.),2.));
    let highlight=pow(saturate(dot(n,normalize(eye+l))),52.);
    let env=0.20+0.53*sky+0.69*lightbox+0.48*window+0.37*overhead;
    let shaded=base*(0.36+0.53*saturate(dot(l,n)))+f.fill.rgb*0.06;
    let spec=vec3f(1.,0.96,0.86)*(0.55*highlight+0.14*overhead)+f.rim.rgb*(0.16*floor_glow+0.13*fresnel);
    let steel=shaded*0.64+base*env*0.63+spec+f.steel.rgb*(0.26*lightbox+0.24*window);
    let brass=vec3f(1.,0.63,0.18)*(env+0.2*saturate(dot(n,l)))+vec3f(1.,0.92,0.68)*(0.34*lightbox+0.38*window+0.31*overhead+0.64*highlight)+f.rim.rgb*0.095*floor_glow;
    if material==3.{return colour(base*0.97+spec*0.65,1.);}
    if rubber{return colour(shaded+spec*0.23+vec3f(0.034)*env,1.);}
    return colour(select(steel,brass,gold),1.);
}
// A lit window with a liquid behind it (viewer/liquid.rs): tint = the place in the liquid and 8 + its look. The model stands turned in its
// own way, so the way to the eye is carried into the liquid's axes by how both places change over the screen.
fn liquid_window(v:Surface,q:vec3f,dq:mat2x3f,dp:mat2x3f)->vec3f {
    let n=normalize(v.normal); let eye=normalize(v.eye);
    let np=normalize(cross(dp[0],dp[1])); let nq=normalize(cross(dq[0],dq[1]));
    let aa=dot(dp[0],dp[0]); let ab=dot(dp[0],dp[1]); let bb=dot(dp[1],dp[1]); let det=max(aa*bb-ab*ab,1e-20);
    let across=mat2x3f((dp[0]*bb-dp[1]*ab)/det,(dp[1]*aa-dp[0]*ab)/det);
    let long=sqrt((aa+bb)/max(dot(dq[0],dq[0])+dot(dq[1],dq[1]),1e-20));
    let own_n=dq*(n*across)*long+nq*dot(n,np); let own_eye=dq*(eye*across)*long+nq*dot(eye,np);
    let low=textureSampleLevel(page,linear_sampler,v.uv+vec2f(0.,0.5),0.);
    let px=max(length(dq[0]),length(dq[1]));
    let l=lq_glass(u32(v.tint.a-7.5),q,normalize(own_n),normalize(own_eye),px,f.screen.z,lq_rim(low.g));
    // The studio's axes: y up here, z up in the material's lamps.
    let up=vec3f(n.x,-n.z,n.y); let to=vec3f(eye.x,-eye.z,eye.y);
    let c=l.light*1.6+vec3f(.50,.66,.74)*l.frost*.25+lq_shine(up,to,l.frost,px);
    return pow(clamp(c*(1.+c*.05)/(1.+c*.75),vec3f(0.),vec3f(1.)),vec3f(1./2.2));
}
@fragment fn lit(v:Surface) -> @location(0) vec4f {
    let raw = textureSample(page,linear_sampler,v.uv);
    let dq = mat2x3f(dpdx(v.tint.rgb),dpdy(v.tint.rgb)); let dp = mat2x3f(-dpdx(v.eye),-dpdy(v.eye));
    if v.tint.a > 7.5 {
        let glass=smoothstep(.10,.35,textureSampleLevel(page,linear_sampler,v.uv+vec2f(0.,.5),0.).b);
        return colour(mix(raw.rgb*0.6,liquid_window(v,v.tint.rgb,dq,dp),glass),1.);
    }
    if v.uv.x < -4095.5 && v.uv.x > -4096.5 {return display_finish(v);}
    let coat = v.tint.rgb*(0.62+0.57*dot(raw.rg,vec2f(0.68,0.32)))+0.13*smoothstep(0.71,1.,raw.b);
    let texel = select(raw*v.tint,vec4f(coat,1.),v.tint.a<0.);
    if texel.a < 0.25 { discard; }
    let n = normalize(v.normal+vec3f(0.,0.,0.000001));
    let eye = normalize(v.eye);
    let light = normalize(f.light.rgb);
    let specular = pow(saturate(dot(n,normalize(light+eye))),42.);
    let fresnel = pow(1.-abs(clamp(dot(n,eye),-1.,1.)),3.);
    let bounce = saturate(dot(n,normalize(vec3f(0.6,-0.75,0.1))));
    let strip = pow(saturate(dot(reflect(-eye,n),normalize(vec3f(0.4,0.86,-0.3)))),16.);
    let metal = 1.-saturate((max(texel.r,texel.g)-min(texel.g,texel.b))*1.6);
    let lit_rgb = texel.rgb*(f.fill.rgb*0.70+f.key.rgb*max(0.,dot(n,light))+f.rim.rgb*bounce*0.25)
        + f.key.rgb*specular*0.48 + f.rim.rgb*fresnel*0.23 + f.steel.rgb*strip*(0.26+0.69*metal);
    return colour(lit_rgb,smoothstep(0.25,0.72,texel.a));
}

struct Holo {
    @builtin(position) pos: vec4f,
    @location(0) local: vec2f,
    @location(1) extent: vec2f,
    @location(2) textured: f32,
}
@vertex fn plane(@builtin(vertex_index) i:u32,@location(0) rect:vec4f,@location(1) options:vec4f) -> Holo {
    let span = rect.zw*0.5;
    let local = quad(i)*(span+min(span.x,span.y)*f.light.w*4.);
    let w = 1.+options.x*local.x/span.x;
    return Holo(vec4f(ndc(rect.xy+local/w)*w,0.,w),local,span,options.y);
}
@fragment fn hologram(v:Holo) -> @location(0) vec4f {
    let unit = min(v.extent.x,v.extent.y)*2.;
    let d = abs(v.local)-v.extent;
    let dist = max(max(d.x,d.y),(d.x+d.y+unit*f.key.w)*0.707107);
    let aa = max(fwidth(dist)*0.65,0.5);
    let stroke = band(dist,unit*f.fill.w*0.5,aa);
    let glow = exp(-abs(dist)/max(unit*f.light.w*0.5,0.1));
    let uv = 0.5+0.5*v.local/v.extent;
    let data = textureSample(page,linear_sampler,clamp(uv,vec2f(0.),vec2f(1.)))*v.textured;
    let inside = 1.-smoothstep(-aa,aa,dist);
    let tint = f.panel.rgb*(1.4-0.79*uv.y)+f.haze.rgb*0.15;
    let body = tint*(1.-data.a)+data.rgb;
    let rgb = mix(f.rim.rgb,body,inside)+f.rim.rgb*(stroke+0.19*glow);
    let alpha = max(max(stroke,glow*0.46),inside*mix(f.panel.w,1.,data.a));
    return colour(rgb,alpha*f.screen.w);
}

// The glass wheel composites over gameplay. Its centre is clear for a real rotating mesh.
fn wheel(px: vec2f, unit:f32) -> vec4f {
    let v = (px-f.screen.xy*0.5)/unit;
    let x = v.x-v.y*0.036;
    let p = vec2f(x,v.y/0.945);
    let r = length(p);
    let turn = atan2(p.x,-p.y+0.0001)*1.27323954;
    let selected = abs(fract((turn-f.appearance.z)/8.+0.5)-0.5)*8.;
    let rim = band(r-262.,1.4,0.9)+band(r-252.,0.9,0.75)+band(r-125.,1.1,0.7);
    let wedge = select(0.,1.,f.appearance.z<8.)*(1.-smoothstep(0.47,0.50,selected))*smoothstep(122.,129.,r)*(1.-smoothstep(249.,253.,r));
    let seam = (1.-smoothstep(0.,0.012,abs(fract(turn)-0.5)))*step(126.,r)*step(r,249.);
    let side = length(p-vec2f(0.,8.));
    let glow = exp(-abs(r-261.)*0.10)+exp(-abs(r-125.)*0.11);
    let tint = f.panel.rgb*(0.6+0.58*saturate(1.-r/270.)+0.35*cos(turn*0.79+1.));
    let gold=mix(vec3f(0.82,0.39,0.045),vec3f(1.,0.88,0.43),smoothstep(112.,255.,r));
    let core=vec3f(0.025,0.066,0.15)+f.haze.rgb*0.22*exp(-r*r/9800.);
    let recess=tint+f.rim.rgb*0.085*band(r-231.,3.,17.);
    let glass=mix(select(core,recess,r>125.),gold,wedge)+f.rim.rgb*(rim+0.47*seam+0.27*glow)
        +f.spark.rgb*0.29*exp(-abs(selected-0.46)*17.)*wedge;
    let body = select(glass,f.steel.rgb*0.55+f.rim.rgb*band(side-263.,1.,1.),r>264. && side<=265.);
    return colour(body,max(0.12,max(0.968*step(min(r,side),265.),max(glow,max(rim,wedge)))));
}

// Invert the mild perspective on the two wings. CPU pointer mapping uses this same
// function. The tab strip and footer are fixed while list contents recede inward.
@fragment fn sheet(@builtin(position) pos:vec4f) -> @location(0) vec4f {
    let unit = min(f.screen.x/1280.,f.screen.y/720.);
    let offset = round(0.5*(f.screen.xy-vec2f(1280.,720.)*unit));
    let d = (pos.xy-offset)/unit;
    let tilt = (d.y-360.)*f.appearance.y*clamp((abs(d.x-640.)-160.)/400.,0.,1.)
        *clamp(min(d.y-100.,655.-d.y)/72.,0.,1.);
    let wheel_mode = f.appearance.x==2.;
    // Leave the centre intact. A sign step alone drops 28 design pixels at entry.
    let wing=sign(d.x-640.)*clamp((abs(d.x-640.)-260.)/300.,0.,1.);
    let slide=wing*14.*(1.-f.screen.w)*clamp(min(d.y-100.,655.-d.y)/72.,0.,1.);
    let uv = (pos.xy+select(vec2f(slide,-tilt),vec2f(0.),wheel_mode)*unit)/f.screen.xy;
    let ink = textureSample(page,linear_sampler,uv);
    let top = ink.rgb/max(ink.a,0.00001);
    if wheel_mode { return vec4f(top,ink.a); }
    let photo_uv=preview_uv(pos.xy);
    if f.appearance.x==4. && all(photo_uv>=vec2f(0.)) && all(photo_uv<=vec2f(1.)){return vec4f(0.);}
    let v = min(pos.xy,f.screen.xy-pos.xy)/unit;
    let dist = min(min(v.x,v.y),0.707107*(v.x+v.y-38.));
    let rail = band(dist-7.,0.74,0.58);
    let glint = exp(-abs(dist-7.)*0.32);
    let horizontal = abs(pos.x-f.screen.x*0.5)/unit;
    let lip = min(21.-v.y,117.-horizontal-v.y);
    let notch = step(0.,lip);
    let metal = f.steel.rgb*(0.45+0.5*cos(v.y*0.46))+f.rim.rgb*0.8*band(v.y-17.,0.8,0.6);
    let body = mix(f.steel.rgb*0.66,f.rim.rgb,rail)+f.rim.rgb*glint*0.49;
    let edge = max(notch,max(0.31*glint,max(rail,band(dist-4.,1.5,0.8))));
    let a = ink.a + edge*(1.-ink.a);
    let result = (ink.rgb + mix(body,metal,notch)*edge*(1.-ink.a))/max(a,0.00001);
    let scan = exp(-abs(d.x-1480.*f.screen.w)*0.014)*(1.-f.screen.w);
    return vec4f(result+scan*f.rim.rgb*0.16,a*(0.82+0.18*f.screen.w));
}
