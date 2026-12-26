// P35 Studio rays.wgsl + scene.wgsl, dv_stands and dv_reflection closure.
// Frame and resources use the winner layout. Keep radiance linear until presentation.
const l03_DV_CENTER=vec3f(462.39,814.81,212.);
const l03_ST_FIXED_COAT=false;
var<private> l03_st_pixel:vec2f;
var<private> l03_coat_centre:bool;
struct l03_AtDust {
    color:vec3f,frequency:f32, velocity:vec3f, size:f32, density:f32, twinkle:f32, daylight:f32,
}
fn l03_st_clear(p:vec3f,ab:vec3f,bias:f32,mask:u32)->f32 {
    let d=max(length(ab),.002);
    var rq:ray_query;
    rayQueryInitialize(&rq,world,RayDesc(5u,mask,.001,max(.002,d-bias),p,ab/d));
    rayQueryProceed(&rq);
    let r=rayQueryGetCommittedIntersection(&rq);
    return select(.0,1.,r.kind==0u);
}
fn l03_st_shadow(p:vec3f,src:vec3f,strip:vec4f,face:vec3f,soft:bool,actor:f32)->f32 {
    let ray=src-p;
    let bias=max(.031,strip.w*.43);
    let lit=l03_st_clear(p,ray,bias,3u);
    if(l03_coat_centre){return lit;}
    let l=l03_st_axis(ray);
    let anchor=eye()+vec3f(.0,.0,.68);
    let near=length(p+max(.0,dot(anchor-p,l))*l-anchor);
    let span=clamp(dot(anchor-p,l)/max(length(ray),.01),.0,1.);
    let hero=actor<.01 && near<1.38+span*strip.w && p.z<anchor.z+.69;
    if(!soft && !hero){return lit;}
    let x=select(vec3f(0.,0.,1.),vec3f(1.,0.,0.),abs(l.z)>.75);
    let ax=l03_st_axis(cross(l,x))*strip.w*.78;
    let ay=cross(ax,l);
    let tube=strip.xyz*.517;
    var sum=lit;
    let seed=select(fract(52.982*fract(dot(floor(l03_st_pixel),vec2f(.06711056,.00583715)))),.5,l03_ST_FIXED_COAT);
    let phase=seed*6.2831853;
    let close=distance(eye(),p)<13.;
    let main=hero || (actor<.01 && strip.w>.8 && close);
    let n=select(select(3u,6u,main),6u,l03_ST_FIXED_COAT);
    var total=1u;
    var budget=n;
    for(var j=0u;j<budget;j++) {
        let v=f32(j);
        let a=select(phase+v*2.399963,floor(v*.5)*2.399963+3.14159265*(v%2.),l03_ST_FIXED_COAT);
        let r=sqrt(select(fract(.37+.75487767*v+.085*seed),fract(.5+.75487767*floor(v*.5)),l03_ST_FIXED_COAT));
        let z=sin(a)*r;
        let extent=(cos(a)*r)*ax+z*ay+tube*select(fract(.314+.5698403*v+.041*seed)*2.-1.,(fract(.37+.5698403*floor(v*.5))*2.-1.)*(1.-2.*(v%2.)),l03_ST_FIXED_COAT);
        sum+=l03_st_clear(p,ray+extent,bias,3u);
        total++;
        if(j+1u==n && (hero || (sum>.0 && sum<f32(total)))) {
            budget=select(select(8u,23u,main),32u,l03_ST_FIXED_COAT);
        }
    }
    return sum/f32(total);
}
fn l03_st_octahedron(bits:u32)->vec3f {
    let b=vec2f(f32((bits>>12u)&1023u),f32(bits>>22u))*(2./1023.)-1.;
    let z=1.-abs(b.x)-abs(b.y);
    let a=select(b,(1.-abs(b.yx))*sign(b),z<0.);
    return l03_st_axis(vec3f(a,z));
}
fn l03_dv_corner(a:u32)->vec2f{
    return vec2f(f32(a&63u),f32((a>>6u)&63u))*(1./63.);
}
fn l03_dv_uv(a:vec4u,bc:vec2f)->vec2f {
    let v=l03_dv_corner(a.x);
    return v+bc.x*(l03_dv_corner(a.y)-v)+bc.y*(l03_dv_corner(a.z)-v);
}
fn l03_dv_hash(p:vec3f)->f32{
    let m=fract(p*vec3f(.1031,.103,.0973));
    let n=m+dot(m,m.yzx+33.33);
    return fract((n.x+n.y)*n.z);
}
fn l03_dv_marquee(uv:vec2f,d:f32,slot:u32,t:f32)->vec3f {
    let h=uv*2.-1.;
    let rim=1.-smoothstep(.85,.96,abs(h.y));
    let hot=vec3f(1.86,.239,.018);
    let ice=vec3f(.117,.561,1.63);
    let lamps=vec3f(1.76,.923,.291);
    let color=vec3f(.014,.019,.071);
    let u=uv.x*9.-t*.71-abs(h.y)*.305;
    let led=fract(uv*vec2f(173.,12.))-.5;
    let grid=mix(.773,1.107,smoothstep(.57,.98,1.-dot(led,led)));
    let dotGain=mix(grid,1.,smoothstep(15.,43.,d));
    let wing=1.-smoothstep(.174,.237,abs(fract(u)-.5));
    let group=1.-smoothstep(.246,.309,abs(fract((u+.3)*.25)-.5));
    if(slot==24u){
        let core=wing*group*rim;
        let edge=1.-smoothstep(.048,.151,abs(abs(h.y)-.723));
        let leader=pow(max(.0,sin(u*.781+t*.55)),4.);
        return (color+mix(ice,hot,.883+.104*sin(u*.18))*core*(.248+.29*leader)
              +ice*(.186+.217*leader)*edge*(1.-group))*dotGain;
    }
    if(slot==26u){
        let rows=floor(h.y*6.);
        let last=abs(fract(h.y*6.)-.5);
        let lo=1.-smoothstep(.247,.399,last);
        let flag=.257+.686*abs(sin(t*1.516+rows*.65));
        let dash=lo*(1.-smoothstep(flag-.07,flag+.03,abs(h.x)))*rim;
        let edge=1.-smoothstep(.036,.103,abs(abs(h.x)-.93));
        let bar=max(.0,dash-.841*smoothstep(.04,.152,abs(h.x))*.68);
        return (color+mix(ice,hot,.41+.38*sin(rows*.46+t*.533))*bar*.413+
            ice*(.089+.058*lo)*edge)*dotGain;
    }
    if(slot==25u || slot==30u){
        let xy=vec2f(h.x*select(1.35,1.07,slot==30u),h.y*select(1.,1.24,slot==30u));
        let x=abs(xy);
        let radius=length(x);
        let spoke=min(min(x.y,x.x),abs(x.x-x.y)*.628);
        let star=(1.-smoothstep(.745,.836,radius+4.4*spoke));
        let tick=fract(uv.y*41.);
        let pulse=.5+.5*sin(radius*8.-t*3.);
        let core=smoothstep(.271,.334,radius)*star;
        let wave=1.-smoothstep(.074,.131,abs(radius-.677-.089*pulse));
        let bevel=smoothstep(.785,.84,abs(h.y))*(1.-smoothstep(.88,.947,abs(h.y)));
        let edge=smoothstep(.911,.956,abs(h.x));
        let stripes=smoothstep(.42,.91,x.x)*wing*rim;
        let beam=1.-smoothstep(.04,.087,abs(radius-.221));
        let signal=color+hot*(.441*core+.169*wave+.245*stripes)
            +lamps*(beam*.612+.523*core*pulse)+ice*(wave*.148+bevel*.369+edge*.21);
        return (signal+vec3f(.054,.014,.11)*(1.-smoothstep(.16,1.5,radius)))
            *mix(.827+.206*tick,1.,smoothstep(12.,35.,d));
    }
    if(slot==27u){
        let pane=smoothstep(.04,.137,abs(uv.y-.5));
        let stripe=pow(.5+.5*cos((uv.x-.5)*53.+t*1.72),4.);
        return color+(ice*(.086+.213*stripe)+hot*.124)*rim*(.28+.722*pane)*dotGain;
    }
    if(slot==23u || slot==29u){
        let bars=1.-smoothstep(.174,.407,abs(fract(uv.x*12.)-.5));
        return color+(ice*.35+lamps*(.18+.41*wing))*rim*bars;
    }
    if(slot==28u){
        let w=fract(uv*vec2f(16.,32.))-.5;
        let mesh=1.-smoothstep(.23,.52,length(w));
        let heat=smoothstep(-.61,.94,-h.y);
        return (vec3f(.045,.044,.072)+hot*(.012+.237*heat))*(1.-mesh*.829);
    }
    return color+ice*rim*dotGain*(.33+.36*wing);
}
fn l03_dv_color(slot:u32,p:vec3f,uv:vec2f,d:f32)->vec3f {
    let base=array<vec3f,16>(vec3f(.046,.051,.097),vec3f(.127,.151,.208),
        vec3f(.661,.717,.804),vec3f(.399,.418,.511),vec3f(.746,.37,.056),
        vec3f(.449,.218,.088),vec3f(.023,.274,.32),vec3f(.732,.103,.041),
        vec3f(.184,.082,.289),vec3f(.283,.296,.352),vec3f(.513,.111,.048),
        vec3f(.046,.031,.072),vec3f(.098,.087,.113),vec3f(.071,.064,.11),
        vec3f(.086,.202,.361),vec3f(.009,.011,.033));
    if(slot<16u){return base[slot];}
    if(slot>=150u && slot<=156u){return l03_lee_colour(slot,p,uv,d);}
    if(slot>=160u && slot<192u){return l03_pt_color(slot,p,uv,d);}
    if(slot>=144u && slot<160u){return l03_bk_colour(slot,p,uv,d);}
    if(slot>=124u && slot<144u){return l03_ht_blade(slot,p,uv,d);}
    if(slot>=44u && slot<116u){return l03_ct_masonry(slot,p,uv,d);}
    if(slot>=116u && slot<124u){return l03_ct_molding(slot);}
    if(slot>=36u && slot<44u){return l03_ct_patina(slot,p,uv,d);}
    let variation=.02+.1*l03_dv_hash(floor(p*1.4));
    return vec3f(.037,.022,.09)+vec3f(variation);
}
fn l03_dv_emit(slot:u32,p:vec3f,uv:vec2f,d:f32)->vec3f {
    if(slot>=160u && slot<192u){return l03_pt_radiance(slot,p,uv);}
    if(slot<16u || (slot>=144u && slot<160u)){return vec3f(.0);}
    if(slot>=124u && slot<144u){return l03_ht_glow(slot,p,uv,d);}
    let t=cam.now.w;
    if(slot>=23u && slot<32u){return l03_dv_marquee(uv,d,slot,t);}
    if(slot==33u){
        let v=uv*2.-1.;
        let localEye=1.-smoothstep(.222,.504,length(vec2f(abs(v.x)-.554,v.y*.412)));
        let flare=pow(max(.0,sin((p.x+p.y+p.z)*2.65+t*1.45)),22.);
        let tone=mix(vec3f(.921,.032,.097),vec3f(.206,.861,1.92),smoothstep(.2,.52,cos(p.z*6.+p.y*.09)));
        return tone*localEye*(.61+flare*2.85);
    }
    if(slot>=32u){return vec3f(.0);}
    let tones=array<vec3f,7>(vec3f(3.75,1.427,.413),vec3f(.371,1.347,3.664),
        vec3f(.106,.312,1.135),vec3f(2.13,.327,.072),vec3f(1.87,.074,.039),
        vec3f(2.28,2.414,3.36),vec3f(.964,.338,2.917));
    return tones[slot-16u];
}
fn l03_dv_reflection(p:vec3f,v:vec3f,d:f32,b:vec4u,bc:vec2f)->vec3f {
    let slot=b.w&1023u;
    let uv=l03_dv_uv(b,bc);
    let col=l03_dv_color(slot,p,uv,d);
    let n=l03_st_geom(l03_st_octahedron(b.w),v);
    var emission=l03_dv_emit(slot,p,uv,d);
    if(slot>=36u && slot<44u){emission+=l03_ct_lamps(slot,p,n,v,uv,d);}
    if(slot>=44u && slot<116u){emission+=l03_ct_terrace(slot,p,n,v,uv,d);}
    if(slot>=116u && slot<124u){emission+=l03_ct_arcade(slot,p,n,v,uv,d);}
    return col*(.106+l03_at_open(n)*.33)+min(vec3f(2.4),emission);
}
fn l03_dv_stands(p:vec3f,v:vec3f,d:f32,a:vec4u,bc:vec2f,pixel:vec2f)->vec3f {
    let slot=a.w&1023u;
    let uv=l03_dv_uv(a,bc);
    let w=vec3f(1.-bc.x-bc.y,bc);
    let g=l03_st_geom(l03_st_octahedron(a.w),v);
    let nv=l03_st_octahedron(a.x)*w.x+l03_st_octahedron(a.y)*w.y+l03_st_octahedron(a.z)*w.z;
    let n=l03_st_select(g,nv,v);
    var emit=l03_dv_emit(slot,p,uv,d);
    let cupola=slot>=36u && slot<44u;
    if(cupola){emit+=l03_ct_lamps(slot,p,n,v,uv,d);}
    if(slot>=44u && slot<116u){emit+=l03_ct_terrace(slot,p,n,v,uv,d);}
    if(slot>=116u && slot<124u){emit+=l03_ct_arcade(slot,p,n,v,uv,d);}
    let ceramic=slot==2u || slot==7u || slot==8u;
    let glass=slot==14u || slot>=16u;
    let grain=l03_dv_hash(floor(p*34.74))-.5;
    let col=l03_dv_color(slot,p,uv,d)*(1.+grain*.036);
    let key=room[1028];
    let direct=room[1029].rgb;
    var penumbra=.0;
    let nl=max(.0,dot(n,key.xyz));
    if(nl>.01 && key.w>.013 && dot(g,key.xyz)>.0){
        penumbra=l03_st_clear(p+g*.015,key.xyz*690.,.008,1u);
    }
    let half=l03_st_axis(v+key.xyz);
    let h=clamp(dot(n,half),.0,1.);
    let plant=slot>=124u && slot<192u;
    let spec=pow(h,select(48.,89.,glass))*select(1.,.181,plant);
    let irradiance=l03_at_irradiance(p,n);
    let horizon=l03_at_open(n);
    let rim=pow(1.-clamp(dot(n,v),.0,1.),3.);
    let sky=l03_at_open(reflect(-v,n));
    let env=sky*(.041+rim*.263)*select(.78,1.46,glass)*select(1.,.143,plant);
    let aolight=.689+.311*irradiance.w;
    let bulk=col*(.129+irradiance.rgb*.425+horizon*.328);
    let sun=direct*(key.w*penumbra)*(nl*col+.47*spec);
    let r=select(.363,.261,ceramic || glass);
    let setlight=l03_dv_illumination(p,n,v,col,r,1.,(bulk+env+sun)*aolight);
    var lit=emit+setlight;
    if(plant && slot>=150u){
        let basal=smoothstep(.0,.83,uv.y);
        let shade=.532+.372*basal;
        let leaf=l03_ht_scatter(col,n,v,key.xyz,p,uv,sky,irradiance.w);
        lit=emit+setlight*shade+leaf*select(.639,select(.21,.0,slot<152u),slot<=156u);
    }else if(plant && slot<136u){
        lit+=l03_ht_scatter(col,n,v,key.xyz,p,uv,sky,irradiance.w);
    }
    if(slot>=52u && slot<124u){lit=emit+.363*setlight;}
    if(slot==36u || slot==37u){
        lit=emit+.653*setlight+l03_ct_roof(n,v,uv,key.xyz,penumbra,col,key.w);
    }
    return (l03_at_atmosphere(p,v,d,pixel,lit*room[1030u].w));
}
fn l03_ct_patina(slot:u32,p:vec3f,uv:vec2f,d:f32)->vec3f{
    let stone=array<vec3f,8>(vec3f(.854,.512,.138),vec3f(.462,.217,.068),
        vec3f(.427,.301,.237),vec3f(.092,.263,.194),vec3f(.047,.094,.154),vec3f(.751,.568,.336),
        vec3f(.052,.037,.036),vec3f(.046,.036,.054));
    if(slot==36u){
        let coord=abs(fract(uv.x*12.)-.5)*2.;
        let ridge=smoothstep(.868,.944,coord);
        let join=1.-smoothstep(.007,.036,1.-coord);
        let col=mix(vec3f(.712,.321,.05),vec3f(.977,.683,.199),ridge);
        return col*(1.-.622*join)*(.872+.128*uv.y);
    }
    return stone[slot-36u];
}
fn l03_ct_lamps(slot:u32,p:vec3f,n:vec3f,v:vec3f,uv:vec2f,d:f32)->vec3f {
    if(slot==42u){return vec3f(1.678,.659,.18);}
    if(slot==43u || slot==40u){
        let s=select(3.,2.,slot==43u);
        let q=vec2f(fract(uv.x*s),uv.y)*2.-1.;
        let mask=1.-smoothstep(.754,.934,max(abs(q.x),abs(q.y)));
        let across=l03_st_axis(vec3f(-n.y,n.x,.0));
        let shift=vec2f(dot(v,across),v.z)/max(.21,dot(v,n));
        let cell=vec3f(floor(p.z*.12),floor(uv.x*s),floor(atan2(n.y,n.x)*.91));
        let glass=l03_ct_inside(q,-shift,cell,d*.00042,.61);
        let mirror=reflect(-v,n);
        let blue=vec3f(.12,.261,.417)*(.47+.473*(.5+.5*mirror.z));
        let tint=select(blue*1.337,blue*.431,slot==43u);
        let light=select(.363,1.184,slot==43u);
        return (glass*light+tint)*mask*(.71+.477*l03_ct_hash(cell));
    }
    return vec3f(.0);
}
fn l03_ct_roof(n:vec3f,v:vec3f,uv:vec2f,light:vec3f,shine:f32,col:vec3f,key:f32)->vec3f {
    let a=(fract(uv.x*12.)-.5)*2.;
    let ridge=smoothstep(.862,.954,abs(a));
    let seam=smoothstep(.93,.985,abs(a));
    let side=l03_st_axis(vec3f(-n.y,n.x,.0));
    let g=l03_st_axis(n+side*((ridge-1.19*seam)*sign(a)*.401-.037*a));
    let mirror=reflect(-v,g);
    let primary=clamp(dot(mirror,light),.0,1.);
    let sky=l03_at_open(mirror);
    let horizon=pow(max(.0,1.-abs(mirror.z-.073)),7.);
    let sunset=vec3f(1.032,.644,.226)*(.08+.737*pow(primary,13.));
    let warm=horizon*sunset;
    let rim=pow(1.-clamp(dot(g,v),.0,1.),3.);
    let source=room[1029].rgb*(1.9*pow(primary,61.)+.63*pow(primary,16.));
    let scuff=.874+.169*l03_ct_hash(floor(vec3f(uv*vec2f(417.,72.),3.)));
    return (col*(.111+sky*.224)+warm)*scuff+shine*(key*.29+rim*.688)*source+sky*rim*.23;
}
fn l03_ct_masonry(slot:u32,p:vec3f,uv:vec2f,d:f32)->vec3f{
    let tile=array<vec3f,8>(vec3f(.031,.158,.146),vec3f(.413,.421,.362),vec3f(.081,.123,.175),
        vec3f(.217,.193,.123),vec3f(.164,.227,.28),vec3f(.423,.211,.098),vec3f(.133,.233,.056),vec3f(.057,.141,.032));
    if(slot>=52u){return vec3f(.027,.056,.073);}
    let stone=tile[slot-44u];
    if(slot<=47u && d<79. && textureNumLayers(ap_plates)>=43u){
        let q=l03_gd_bed(p,vec3f(.161,.143,.336),false);
        let lod=clamp(log2(max(.01,d*.031)),.0,2.1);
        let coarse=l03_gd_bank(q,lod,false);
        let chalk=l03_gd_bank(q.zxy*4.77,lod,true);
        let grit=coarse.g+chalk.g-.98;
        let patina=sin(21.*q.z+2.67*coarse.r+.33*chalk.b+.93*sin(4.19*q.x+7.*q.y));
        let vein=smoothstep(.911,.999,patina)*smoothstep(.162,.693,coarse.g);
        let ivory=mix(vec3f(.881,.811,.528),vec3f(.303,.611,.49),select(.0,1.,slot==44u));
        let weather=stone*(.981+.144*grit-.053*patina);
        let amount=1.-smoothstep(27.,78.9,d);
        return mix(stone,mix(weather,ivory,.087*vein),amount);
    }
    if(slot<50u){return stone;}
    let leaf=1.-abs(uv.x-.5)*.49;
    let seed=l03_ct_hash(floor(p*1.713));
    let speckle=(.73+.611*seed)*(.633+.407*uv.y);
    return stone*leaf*speckle;
}
fn l03_ct_terrace(slot:u32,p:vec3f,n:vec3f,v:vec3f,uv:vec2f,d:f32)->vec3f {
    if(slot==48u){return vec3f(.471,.878,1.39)*(.337+.619*(1.-smoothstep(68.,267.,d)));}
    if(slot<52u){return vec3f(.0);}
    let mark=slot-52u;
    let signum=mark/16u;
    let col=f32((mark&15u)+1u);
    let u=uv.x*col;
    let q=2.*vec2f(fract(u),uv.y)-1.;
    let rim=abs(q);
    let t=l03_st_axis(vec3f(-n.y,n.x,.0));
    let localRoom=vec3f(floor(u+.000027),round(dot(p,n)*.257),floor(p.z*.083));
    let island=l03_ct_hash(localRoom+vec3f(.347,.457,.0));
    let wall=l03_ct_hash(localRoom.yzz);
    let facing=clamp(dot(n,v),.142,1.);
    let parallax=vec2f(-dot(v,t),-v.z)/facing;
    let foot=clamp(d*.00049/facing,.009,.409);
    let thick=select(.799,.894,signum==0u || signum==2u);
    let top=select(.888,.721,signum==1u);
    let deck=max(rim.x-thick,rim.y-top);
    let trim=max(1.-smoothstep(.049,.112+foot,abs(deck)),.0);
    let activePane=1.-smoothstep(-.037-foot,.034+foot,deck);
    let lit=l03_ct_inside(q,parallax,localRoom,foot,.694);
    let shadow=.72+.28*smoothstep(-.72,.091,q.y);
    let beige=vec3f(.814,.512,.227);
    let glaze=vec3f(.037,.118,.181);
    let ceramic=vec3f(.174,.273,.376);
    let eggshell=vec3f(.163,.19,.207);
    let chrome=array<vec3f,4>(ceramic,eggshell,glaze,vec3f(.036,.174,.159));
    let tint=chrome[signum];
    let reflected=reflect(-v,n);
    let air=l03_at_open(reflected);
    let nearHorizon=pow(max(.0,1.-abs(reflected.z-.161)),7.);
    let glass=mix(tint,air,.191+.414*nearHorizon);
    let rimLight=pow(1.-facing,2.7);
    let shimmer=glass*(.291+.171*wall+.535*rimLight);
    let shade=smoothstep(.842,.973,q.y);
    let drapes=1.-smoothstep(.031,.139+foot,abs(q.x));
    let bar=select(.0,drapes*.612,signum==1u || signum==3u);
    let strength=select(.335,.824,island>.714);
    let warm=select(.017,.432,signum==1u);
    let pastel=mix(vec3f(.731,.929,1.23),vec3f(1.079,.854,.673),warm);
    let interior=lit*strength*pastel+beige*warm*.169;
    let panel=(shimmer+interior)*(1.-bar)*(1.-shade*.728);
    let frame=trim*mix(tint,eggshell,.4)*(.193+.228*shade);
    return mix(frame,panel,activePane)*shadow;
}
fn l03_ct_molding(slot:u32)->vec3f{
    let base=array<vec3f,8>(vec3f(.534,.272,.096),vec3f(.012,.036,.034),vec3f(.011,.026,.057),
        vec3f(.041,.024,.021),vec3f(.031,.061,.079),vec3f(.319,.063,.029),
        vec3f(.231,.393,.49),vec3f(.182,.196,.185));
    return base[slot-116u];
}
fn l03_ct_arcade(slot:u32,p:vec3f,n:vec3f,v:vec3f,uv:vec2f,d:f32)->vec3f{
    if(slot==116u){return vec3f(1.64,.817,.202);}
    if(slot==122u){return vec3f(.312,.691,.934);}
    if(slot==121u){return vec3f(1.73,.14,.12);}
    if(slot==123u){return vec3f(.0);}
    let f=clamp(d*.000407,.007,.257);
    let tangent=l03_st_axis(vec3f(-n.y,n.x,.0));
    let view=clamp(dot(n,v),.172,1.);
    let rosette=slot==120u;
    let q=uv*2.-1.;
    let phi=vec2f(q.x,uv.y);
    let key=vec3f(.953,.473,.149);
    let nickel=key*.276;
    let fresnel=pow(1.-view,3.);
    let mirror=reflect(-v,n);
    let horizon=pow(max(.0,1.-abs(mirror.z-.063)),9.);
    let sky=l03_at_open(mirror)*(.13+.38*fresnel+.26*horizon);
    if(rosette){
        let arc=abs(fract(atan2(phi.y,phi.x+.00001)*2.864789)-.5);
        let edge=abs(length(phi)-.382);
        let fan=(1.-smoothstep(.085-f,.166+f,arc))*smoothstep(.062,.211,length(phi));
        let disk=1.-smoothstep(.009,.047+f,edge);
        let tinted=vec3f(.013,.052,.064)+sky*.397;
        let glass=mix(tinted,nickel,.664*max(fan,disk));
        return glass+vec3f(1.61,.789,.241)*(1.-smoothstep(.037,.129+f,length(phi)));
    }
    let panes=select(vec2f(3.,4.),vec2f(4.,5.),slot==118u);
    let axis=uv*panes;
    let local=fract(axis)*2.-1.;
    let index=floor(axis);
    let id=vec3f(index.x,index.y,round(dot(p,n)*.851));
    let tangentRay=-vec2f(dot(v,tangent),v.z)/view;
    let lit=l03_ct_inside(local,tangentRay,id,f,.67);
    let metal=1.-smoothstep(.025,.061+f,abs(abs(q.x)-.623));
    let glass=max(abs(local.x),abs(local.y));
    let groove=1.-smoothstep(.783-f,.947+f,glass);
    let bottom=smoothstep(.0,.116,uv.y)*(1.-smoothstep(.817,1.,uv.y));
    let tone=select(vec3f(.421,.871,1.31),vec3f(1.13,.718,.442),slot==119u);
    let shade=smoothstep(.151,.729,l03_ct_hash(id.yzx));
    let main=.521*sky+(.161+.764*shade)*tone*lit*groove;
    let glaze=select(vec3f(.032,.132,.197),vec3f(.017,.153,.143),slot==117u);
    let reflectance=mix(vec3f(.021,.027,.059),glaze,.611+.364*q.y);
    let light=mix(main,reflectance,.263+.267*(1.-bottom));
    return mix(light,nickel+vec3f(.173,.118,.053),metal*.898);
}
fn l03_ht_blade(slot:u32,p:vec3f,uv:vec2f,d:f32)->vec3f{
    let base=array<vec3f,20>(
        vec3f(.118,.279,.049),vec3f(.183,.401,.082),vec3f(.219,.526,.157),
        vec3f(.044,.231,.124),vec3f(.234,.396,.102),vec3f(.783,.108,.031),
        vec3f(.539,.063,.193),vec3f(.957,.336,.037),vec3f(.847,.096,.369),
        vec3f(.396,.061,.543),vec3f(.879,.847,.624),vec3f(.473,.507,.233),
        vec3f(.247,.114,.057),vec3f(.113,.148,.046),vec3f(.058,.136,.047),
        vec3f(.839,.295,.042),vec3f(.871,.388,.092),vec3f(.106,.469,.358),
        vec3f(.197,.172,.051),vec3f(.278,.654,.614));
    let diffuse=base[slot-124u];
    let detail=1.-smoothstep(8.,42.,d);
    let s=abs(2.*uv.x-1.);
    let h=uv.y;
    var surface=diffuse;
    if(slot<=135u){
        let flower=slot>=129u && slot<135u;
        let edge=smoothstep(.72,.996,s);
        let tip=smoothstep(.65,.94,h);
        let rib=1.-smoothstep(.017,.108+.046*(1.-detail),s);
        let height=smoothstep(.013,.941,h);
        let point=(h-s*(.116+.067*s)*(1.-h*.634));
        let veins=abs(fract(point*10.31)-.5);
        let network=(1.-smoothstep(.012,.111,veins))*(1.-smoothstep(.57,.974,s));
        let f=.413+.587*height+.116*edge+.055*tip;
        let gold=mix(vec3f(.547,.713,.117),vec3f(1.,.616,.213),f32(flower));
        let dye=mix(diffuse,gold,.271*tip+.159*edge);
        surface=(dye*(1.+detail*.136*network)+gold*detail*(.19*rib+.019*edge))*f;
        if(flower){
            let tracer=pow(.5+.5*cos(s*22.-h*3.27),8.);
            surface=mix(gold*.861,dye*(.741+.29*h)+tracer*detail*dye*.153,smoothstep(.03,.46,h));
        }
    } else if(slot==136u || slot==137u){
        let rope=slot==137u;
        let q=(uv.x*select(13.,6.,rope)+.23*sin(uv.y*19.42))+uv.y*select(1.3,1.8,rope);
        let grain=pow(.5+.5*cos(q*6.283),6.);
        let age=.763+.139*cos(p.z*.751+p.x*2.35-p.y*.734);
        surface=diffuse*(age+.146*detail*(.5-grain));
        if(textureNumLayers(ap_plates)>=43u && d<115.){
            let knot=l03_gd_bank(p*vec3f(.221,.231,.053),clamp(log2(.016*d+.18),.0,2.),false);
            let strip=smoothstep(.311,.713,knot.w);
            let moss=smoothstep(.428,.769,knot.w+.122*cos(.416*p.z+p.y*.65));
            surface=mix(surface*(.602+.799*strip),vec3f(.142,.217,.056),moss*.693);
        }
    } else if(slot==141u || slot==143u){
        let pattern=sin(p.x*24.3+p.z*8.6)*sin(p.y*26.7-p.z*16.2);
        let flecks=smoothstep(.64,.83,pattern)*detail;
        surface=diffuse*(.45+.674*smoothstep(.0,.886,h))+flecks*vec3f(.292,.403,.221);
    }
    return surface;
}
fn l03_ht_glow(slot:u32,p:vec3f,uv:vec2f,d:f32)->vec3f{
    if(slot==140u){return vec3f(2.784,.971,.133)*(.861+.12*sin(2.1*cam.now.w+p.x*.31));}
    if(slot==139u){return vec3f(.437,.138,.018)*(.583+.416*uv.y);}
    if(slot==143u || slot==141u){
        let pulse=.78+.17*sin(cam.now.w*1.41+p.z*.8+p.x+.631*p.y);
        let crest=smoothstep(.86,.99,uv.y);
        let vein=pow(.5+.5*cos(uv.x*113.097+uv.y*.64),4.);
        let fan=.096+.19*uv.y+vein*(1.-smoothstep(8.,36.,d))*.271+.43*crest;
        let ring=select(.069,fan,slot==143u);
        return mix(vec3f(.099,.763,.442),vec3f(.256,1.217,.806),crest)*pulse*ring;
    }
    return vec3f(.0);
}
fn l03_ht_scatter(col:vec3f,n:vec3f,v:vec3f,sun:vec3f,p:vec3f,uv:vec2f,sky:vec3f,vis:f32)->vec3f{
    let back=clamp(-dot(n,sun),.0,1.);
    let peak=.477+.523*pow(max(.0,-dot(sun,v)),4.);
    let vein=abs(2.*uv.x-1.);
    let rim=pow(1.-clamp(dot(n,v),.0,1.),2.);
    let wax=.34*smoothstep(.78,.97,vein)+rim*.23;
    let high=.24+.76*smoothstep(.0,.63,uv.y);
    let warm=vec3f(1.06,1.,.639);
    let wrap=(.34+.31*n.z)*(.521+.479*vis);
    return high*(col*warm*(.126+peak*back*(.149+.293*vis)+wrap*.287)+sky*sqrt(col)*(.054+wax*.47));
}
fn l03_bk_colour(slot:u32,p:vec3f,uv:vec2f,d:f32)->vec3f {
    let tones=array<vec3f,16>(
        vec3f(.242,.121,.071),vec3f(.141,.084,.063),vec3f(.333,.174,.084),
        vec3f(.103,.061,.071),vec3f(.066,.031,.026),vec3f(.237,.093,.051),
        vec3f(.635,.133,.037),vec3f(.568,.29,.041),vec3f(.217,.238,.101),
        vec3f(.463,.207,.059),vec3f(.834,.416,.067),vec3f(.5,.091,.031),
        vec3f(.129,.213,.141),vec3f(.936,.551,.146),vec3f(.131,.048,.024),
        vec3f(.856,.122,.043));
    let hue=tones[slot-144u];
    let detail=1.-smoothstep(13.,52.,d);
    if(slot<150u){
        let oxides=.5+.5*sin(p.z*92.+3.218*p.x-p.y*1.118);
        let vein=.5+.5*sin(37.173*p.z+.614*p.x+oxides*.818);
        let stratum=pow(vein,6.)*detail;
        let speck=l03_dv_hash(floor(p*81.3))-.5;
        let dust=mix(hue,vec3f(.316,.174,.086),.233*uv.y);
        return dust*(.326+.694*uv.y-.117*stratum+.092*detail*(oxides+speck));
    }
    let h=uv.y;
    let across=abs(2.*uv.x-1.);
    let tip=smoothstep(.592,1.,h);
    let edge=smoothstep(.687,.943,across);
    let vein=1.-smoothstep(.0,.118,across);
    let line=.5+.5*sin(across*17.+h*7.419+p.z);
    let tint=select(vec3f(.806,.497,.104),vec3f(.991,.323,.044),slot==150u || slot==155u);
    let bud=mix(hue,tint,tip*.347+.172*edge);
    let shade=.263+.789*smoothstep(.0,.81,h);
    return .58*(bud*(.927+.128*line*detail)+vec3f(.117,.056,.023)*vein)*shade;
}
fn l03_pt_hue(k:u32)->vec3f{
    let t=array<vec3f,32>(
        vec3f(.261,.031,.048),vec3f(.097,.024,.044),vec3f(.241,.066,.029),vec3f(.082,.021,.063),
        vec3f(.014,.064,.038),vec3f(.045,.157,.063),vec3f(.059,.026,.097),vec3f(.121,.237,.061),
        vec3f(.137,.248,.17),vec3f(.294,.228,.052),vec3f(.013,.113,.083),vec3f(.043,.134,.037),
        vec3f(.159,.066,.218),vec3f(.49,.024,.085),vec3f(.474,.098,.019),vec3f(.039,.081,.217),
        vec3f(.022,.048,.024),vec3f(.207,.31,.05),vec3f(.043,.024,.021),vec3f(.071,.041,.039),
        vec3f(.453,.249,.029),vec3f(.611,.309,.031),vec3f(.347,.011,.061),vec3f(.351,.208,.123),
        vec3f(.567,.006,.071),vec3f(.521,.062,.007),vec3f(.783,.374,.043),vec3f(.568,.453,.321),
        vec3f(.029,.213,.221),vec3f(.339,.184,.284),vec3f(.236,.006,.008),vec3f(.037,.068,.186));
    return t[min(31u,k-160u)];
}
fn l03_pt_color(k:u32,p:vec3f,uv:vec2f,d:f32)->vec3f{
    let tone=l03_pt_hue(k);
    let far=1.-smoothstep(6.,34.,d);
    let near=1.-smoothstep(2.,11.,d);
    let t=uv.y;
    let q=uv.x*2.-1.;
    let s=abs(q);
    let pool=.5+.5*sin(p.z*3.47+sin(p.y*8.46)+.531*p.x);
    if(k>=176u){
        let heart=1.-smoothstep(.0,.572,length(uv-.5));
        let pore=l03_dv_hash(floor(p*249.1))-.5;
        let speck=1.+pore*.291*near;
        return mix(tone,tone*vec3f(1.36,1.243,.592),heart)*speck;
    }
    let cut=1.-smoothstep(.0,.034+.061*(1.-t)+.01*far,s);
    let margin=smoothstep(.86,.99,s);
    let tissue=smoothstep(.76,.994,t+.09*s*s+.04*sin(q*9.39+pool));
    let warp=8.631*t-1.11*s-.638*s*s+.091*sin(19.*s+3.*t)+.326*step(.0,q);
    let lines=.5+.5*cos(warp*6.283185);
    let branch=smoothstep(.873,.991,lines)*far*(1.-.78*s);
    let hair=(.5+.5*cos(251.51*t+58.911*q-15.*lines+17.71*s))*near;
    let film=.5+.5*sin(43.371*q+cos(17.189*q+t*4.31)+8.*t);
    let exposed=smoothstep(.18,.721,t);
    let older=k==162u || k==164u || k==165u || k==168u || k==169u;
    let rim=select(tone*vec3f(1.199,1.171,.817),vec3f(.277,.059,.034),older);
    let wax=mix(tone,rim,tissue*(.483+.308*pool));
    let pigment=mix(wax,vec3f(.174,.216,.063),.071*film*far+.086*pool);
    let tint=select(vec3f(.815,.976,.773),vec3f(1.12,.841,.538),older);
    let fibres=tint*(.047*cut+.029*branch+.061*margin+.006*hair);
    let fold=.287+.694*exposed+.071*pool+.128*s*s;
    let veinShade=.896+.133*film*far-.137*branch+.052*hair;
    return fold*(pigment*veinShade+fibres);
}
fn l03_pt_radiance(k:u32,p:vec3f,uv:vec2f)->vec3f{
    if(k<180u){return vec3f(.0);}
    let temp=.117+.143*smoothstep(.394,.76,uv.y);
    let pulse=.874+.126*sin(cam.now.w*1.97+p.x+p.z*3.71);
    if(k==184u || k==188u){return l03_pt_hue(k)*pulse*(.74+.36*smoothstep(.083,.4,abs(uv.x-.5)));}
    return l03_pt_hue(k)*temp;
}
fn l03_lee_colour(slot:u32,p:vec3f,uv:vec2f,d:f32)->vec3f{
    let tones=array<vec3f,7>(
        vec3f(.11,.055,.034),vec3f(.24,.14,.08),vec3f(.18,.16,.115),
        vec3f(.113,.113,.079),vec3f(.33,.197,.082),vec3f(.21,.096,.043),vec3f(.31,.166,.074));
    let tone=tones[slot-150u];
    let detail=1.-smoothstep(3.,16.,d);
    let grain=sin(uv.x*38.+p.z*6.+sin(p.x*19.+p.y*12.));
    let fold=1.-smoothstep(.0,.11,abs(uv.x-.5));
    let streak=select(.075*grain+.13*fold,.19*grain,slot<152u);
    let dust=smoothstep(.57,1.,uv.y);
    return mix(tone,vec3f(.32,.204,.128),.14*dust)*(.31+.69*uv.y+detail*streak);
}
fn l03_st_axis(a:vec3f)->vec3f {return a*inverseSqrt(max(1.e-22,dot(a,a)));}
fn l03_st_y(c:vec3f)->f32 {return dot(c,vec3f(.235,.68,.085));}
fn l03_st_max(c:vec3f)->f32 {return max(c.x,max(c.y,c.z));}
fn l03_st_geom(g:vec3f,v:vec3f)->vec3f {
    let n=l03_st_axis(g);
    return select(-n,n,dot(n,v)>=0.);
}
fn l03_st_select(n:vec3f,s:vec3f,v:vec3f)->vec3f {
    let a=l03_st_axis(s);
    let b=select(-a,a,dot(a,n)>=0.);
    return select(n,b,dot(n,b)>.48 && dot(b,v)>.0);
}
fn l03_at_grid(p:vec3f)->vec4f {
    let a=room[1024u];
    let b=room[1025u];
    let cell=floor((p-a.xyz)/max(.001,a.w));
    if(any(cell<vec3f(0.)) || any(cell>=b.xyz)){return vec4f(0.);}
    return room[u32(b.w+cell.x+b.x*(cell.y+b.y*cell.z))];
}
fn l03_at_probe(p:vec3f)->vec3f {
    let cell=l03_at_grid(p);
    if(cell.z<.5){return vec3f(-1.);}
    let a=room[1024u];
    let size=vec3u(room[1026u].xyz);
    let id=u32(cell.z)-1u;
    let brick=vec3u(id%size.x,(id/size.x)%size.y,id/(size.x*size.y));
    let local=fract((p-a.xyz)/a.w);
    return ((vec3f(brick)+(.125+.75*local))/vec3f(size))*vec3f(1.,1.,.2);
}
fn l03_at_open(n:vec3f)->vec3f {
    let a=room[1030u];
    let b=room[1031u];
    let limb=clamp(.5+.5*n.z,0.,1.);
    return mix(b.rgb,a.rgb,limb);
}
fn l03_at_band(a:vec4f,x:vec4f,y:vec4f,z:vec4f,n:vec3f)->vec4f {
    let first=(x*2.-1.)*n.x+(y*2.-1.)*n.y+(z*2.-1.)*n.z;
    let through=clamp(a.w+1.6*first.w,.055,1.);
    let irradiance=2.*a.rgb*a.rgb*max(vec3f(.09),1.+1.72*first.rgb);
    return vec4f(irradiance,through);
}
fn l03_at_backlight(v:vec3f,d:f32)->vec3f {
    if(l03_level!=21.){return vec3f(.0);}
    let near=eye()-vec3f(730.,464.,833.12);
    let radius=length(near.xy);
    if(radius>34. || abs(near.z)>26.){return vec3f(.0);}
    let axis=normalize(vec3f(-v.xy,.0001)).xy;
    let dist=min(d,35.);
    let reach=1.-exp2(-.062*max(.0,dist-2.25));
    let band=exp2(-6.51*(v.z+.117)*(v.z+.117));
    let phase=sin(dot(axis,vec2f(4.64,3.54))+.421*cam.now.w);
    let field=mix(vec3f(.041,.032,.215),vec3f(.123,.019,.106),.5+.5*phase);
    let atmosphere=field*(.196+band*.604);
    return atmosphere*(1.-smoothstep(20.,34.,radius))*reach;
}
fn l03_at_medium(localRoom:u32)->l03_AtDust {
    switch(localRoom){
        case 19u,41u:{
            return l03_AtDust(vec3f(.606,.924,1.),.755,vec3f(.37,-.067,-.621),.0108,.882,.26,.88);}
        case 2u,9u,29u,40u:{
            return l03_AtDust(vec3f(1.34,.916,.266),.486,vec3f(-.097,.09,.062),.011,.419,.984,.53);}
        case 6u,7u,17u,20u,22u,47u:{
            return l03_AtDust(vec3f(1.67,.473,.094),.558,vec3f(.173,.21,.468),.0076,.438,.741,.08);}
        case 21u:{
            return l03_AtDust(vec3f(.267,.603,1.3),.602,vec3f(.133,-.067,-.047),.007,.443,.681,.0);}
        case 1u,4u,18u,42u,43u:{
            return l03_AtDust(vec3f(.967,.719,.366),.566,vec3f(.532,.172,.037),.008,.509,.384,.77);}
        case 8u,27u,28u,48u:{
            return l03_AtDust(vec3f(.178,.634,.734),.61,vec3f(.053,.07,.159),.0076,.43,.331,.13);}
        case 5u,12u,14u,45u:{
            return l03_AtDust(vec3f(.422,.713,.993),.521,vec3f(.312,-.146,-.138),.0091,.382,.546,.68);}
        default:{
            return l03_AtDust(vec3f(.0),.0,vec3f(.0),.0,.0,.0,.0);}
    }
}
fn l03_at_wind_seed(cell:vec3i)->vec4f {
    let v=bitcast<vec3u>(cell);
    var k=v.x*15485863u+v.y*32452843u+v.z*49979687u;
    k=(k^(k>>16u))*0x7feb352du;
    k=(k^(k>>15u))*0x846ca68bu;
    k=k^(k>>16u);
    return vec4f(vec4u(k,k>>8u,k>>16u,k>>24u)&vec4u(255u))*(1./255.);
}
fn l03_at_motes(v:vec3f,z:f32)->vec3f {
    let localRoom=u32(l03_level);
    let kind=l03_at_medium(localRoom);
    let q=2u;
    if(q<2u || kind.density<.001 || z<.53 || 0.>.0){return vec3f(.0);}
    let clock=cam.now.w;
    let wind=kind.velocity*clock;
    let freq=kind.frequency;
    let start=(eye()-wind)*freq;
    let dir=-v;
    let end=min(z,select(9.2,15.,q>=3u));
    let inv=1./max(abs(dir),vec3f(1.e-6));
    let right=dir>vec3f(.0);
    let step=select(vec3i(-1),vec3i(1),right);
    let edge=select(fract(start),1.-fract(start),right);
    var side=edge*inv;
    var cell=vec3i(floor(start));
    var total=vec3f(.0);
    let breath=vec3f(sin(clock*.71),sin(.62*clock+.732),cos(clock*.915));
    let extent=end*freq;
    for(var j=0u;j<24u;j++){
        let seed=l03_at_wind_seed(cell);
        if(seed.w<kind.density){
            let turn=breath*(seed.zxy-.5)*.177;
            let center=vec3f(cell)+.158+.684*seed.xyz+turn;
            let rel=center-start;
            let t=dot(rel,dir);
            let d=t/freq;
            let radius=kind.size*(.6+.88*seed.z);
            let aa=.00079*max(.5,d);
            let r2=radius*radius+aa*aa;
            let delta=rel-dir*t;
            let b2=dot(delta,delta)/(freq*freq);
            if(t>.0 && t<extent && b2<r2*6.){
                let field=l03_at_air(eye()+rel/freq);
                let k=smoothstep(.57,2.44,d)*(1.-smoothstep(.565*end,end,d));
                let penumbra=mix(1.,.04+.96*field.w,kind.daylight);
                let fade=(.5+.5*cos(clock*(1.14+.941*seed.x)+seed.y*48.));
                let twinkle=mix(1.,.056+1.285*fade*fade,kind.twinkle);
                let intensity=k*penumbra*twinkle*(radius*radius/r2);
                let flux=mix(vec3f(.068),min(vec3f(2.),field.rgb),.32);
                let light=kind.color*(.117+.081*field.w)+flux*kind.color;
                let image=exp2(-2.31*b2/r2)+.113*exp2(-.561*b2/r2);
                total+=light*intensity*image;
            }
        }
        let next=min(side.x,min(side.y,side.z));
        if(next>extent){break;}
        let hit=side<=vec3f(next);
        side+=select(vec3f(.0),inv,hit);
        cell+=select(vec3i(0),step,hit);
    }
    return total;
}
fn l03_at_irradiance(p:vec3f,n:vec3f)->vec4f {
    let a=room[1027u];
    let overcast=l03_at_open(n);
    let tc=l03_at_probe(p+n*.409*a.x);
    if(tc.x<0.){return vec4f(overcast*.94,.892);}
    let amb=l03_at_band(textureSampleLevel(bricks,linear,tc,0.),
        textureSampleLevel(bricks,linear,tc+vec3f(0.,0.,.2),0.),
        textureSampleLevel(bricks,linear,tc+vec3f(0.,0.,.4),0.),
        textureSampleLevel(bricks,linear,tc+vec3f(0.,0.,.6),0.),n);
    let mixFill=.19+.16*amb.w;
    return vec4f(overcast*mixFill+amb.rgb*1.126,amb.w);
}
fn l03_at_air(p:vec3f)->vec4f {
    let tc=l03_at_probe(p);
    if(tc.x<0.){return vec4f(0.,0.,0.,room[1033].w);}
    let code=textureSampleLevel(bricks,linear,tc+vec3f(0.,0.,.8),0.);
    return vec4f(exp2(code.xyz*5.)-1.,code.w);
}
fn l03_at_atmosphere(pos:vec3f,v:vec3f,dist:f32,pixel:vec2f,scene:vec3f)->vec3f {
    let fog=room[1032u];
    let over=room[1033u];
    if(dist<.81 || fog.w<=.0){return scene;}
    let extent=min(dist,96.);
    let stage=u32(l03_level);
    let farEye=select(.0,smoothstep(222.,408.,eye().z),stage==10u);
    let parachute=select(.0,smoothstep(146.,277.,eye().z),stage==9u || stage==12u);
    let color=mix(fog.rgb,vec3f(.062,.035,.157),l03_dv_hall(eye()));
    let key=room[1028u];
    let sun=room[1029u].rgb;
    let cosine=clamp(dot(-v,key.xyz),.0,1.);
    let forward=pow(cosine,8.);
    let h=1.-abs(v.z);
    let phase=key.w*forward*(.37+.91*pow(cosine,25.));
    var base=mix(color*.59,color,h);
    base+=sun*phase*.365;
    let radial=1.-exp(-fog.w*(.52*min(13.,dist)+max(.0,dist-13.)));
    let far=smoothstep(max(8.,over.x),max(37.,over.y)*1.24,dist);
    let layered=stage==16u || stage==26u || stage==44u || stage==54u;
    let atten=select(1.,.51+.169*smoothstep(157.,510.,dist),layered);
    let veil=min(.781,radial*.875+far*.31)*atten;
    let night=smoothstep(.045,.224,.266-l03_st_y(color));
    let city=night*smoothstep(69.,176.,dist);
    base=mix(base,base*.581,city);
    let farGlow=vec3f(.085,.028,.049)*city*smoothstep(.024,.244,l03_st_max(scene))*select(.18,1.,key.w>.01);
    var result=mix(scene,base,veil*(1.-.41*parachute))+farGlow;
    if(farEye>.001) {
        let coast=smoothstep(88.,719.,dist);
        let rim=vec3f(.081,.074,.223)*(.21+.41*coast);
        let wall=scene*vec3f(1.034,.967,1.05)*mix(1.,.774,coast);
        result=mix(result,wall+rim+sun*.16*phase,farEye);
    }
    let budget=2u;
    if(budget==0u || extent<1.6){return result;}
    let maximum=select(select(7.,13.,budget>1u),24.,budget>2u);
    let count=i32(clamp(3.+extent*.63,4.,maximum));
    let stride=extent/f32(count);
    let sigma=fog.w*stride;
    let decay=exp(-sigma);
    let jitter=fract(52.982*fract(dot(floor(pixel),vec2f(.06711056,.00583715))));
    var power=1.;
    var scatter=vec3f(0.);
    for(var k=0;k<count;k++){
        let t=(f32(k)+.5+.81*(jitter-.5))*stride;
        let p=eye()-v*t;
        let sample=l03_at_air(p);
        let source=max(vec3f(.0),sample.rgb*1.39-.39*l03_st_y(sample.rgb));
        let near=.34+.66*smoothstep(1.5,6.1,t);
        let lamps=source*(.186+.172*smoothstep(.15,3.8,l03_st_y(source)));
        let sunlit=sample.w*(phase*.57+.044*key.w);
        scatter+=(lamps+sun*sunlit)*power*near;
        power*=decay;
    }
    result+=scatter*(1.-decay)*room[1035].z*(1.-.979*farEye);
    if(room[1037u].y>.5){result+=l03_at_shafts(v,dist);}
    return l03_dv_mist(result+l03_at_backlight(v,dist)+l03_at_motes(v,dist),pos,v,dist);
}
fn l03_at_interval(q:vec3f,d:vec3f,axis:vec3f,spread:f32,radius:f32,reach:f32,dist:f32)->vec2f {
    let v=dot(d,axis);
    let z=dot(q,axis);
    var start=.0;
    var end=dist;
    if(abs(v)>.00001){
        let near=-z/v;
        let far=(reach-z)/v;
        start=max(.0,min(near,far));
        end=min(end,max(near,far));
    }else if(z<.0 || z>reach) {return vec2f(.0);}
    if(end<=start){return vec2f(.0);}
    let f=z*spread+radius;
    let a=1.-v*v*(1.+spread*spread);
    let b=dot(q,d)-v*(z+spread*f);
    let c=dot(q,q)-z*z-f*f;
    if(abs(a)<.00001){
        if(abs(b)<.00001){return select(vec2f(.0),vec2f(start,end),c<=.0);}
        let mid=-.5*c/b;
        if(b>.0){end=min(end,mid);}else{start=max(start,mid);}
    }else{
        let disc=b*b-a*c;
        if(disc<=.0){return select(vec2f(.0),vec2f(start,end),a<.0);}
        let delta=sqrt(disc)/abs(a);
        let mid=-b/a;
        if(a>.0){
            start=max(start,mid-delta);
            end=min(end,mid+delta);
        }else if(v>.0){start=max(start,mid+delta);}
        else{end=min(end,mid-delta);}
    }
    return vec2f(start,end);
}
fn l03_at_head(face:vec4f,point:vec3f)->vec4f {
    if(face.w>=.0 || 1u!=1u || l03_level!=21.) {return face;}
    let radial=point.xy-vec2f(730.,464.);
    let r2=dot(radial,radial);
    if(r2<45. || r2>75.){return face;}
    let x=radial*inverseSqrt(r2);
    let y=vec2f(-x.y,x.x);
    let phase=atan2(x.y,x.x);
    let clock=cam.now.w;
    let swing=sin(clock*1.17+2.*phase);
    let lift=sin(clock*.79-phase);
    let side=mix(.041,.252,1.-smoothstep(.17,.247,-face.w));
    let offset=y*swing+x*lift*.694;
    return vec4f(l03_st_axis(face.xyz+vec3f(offset*side,.0)),face.w);
}
fn l03_at_level(point:vec3f,face:vec4f)->f32 {
    if(face.w>=.0 || 1u!=1u || l03_level!=21.){return 1.;}
    let phase=dot(point.xy-vec2f(730.,464.),vec2f(.77,1.52));
    let speed=cam.now.w*2.68;
    let wave=.5+.5*cos(speed+phase);
    return mix(.697+wave*.612,.948+.097*wave,smoothstep(.15,.256,-face.w));
}
fn l03_at_shafts(v:vec3f,dist:f32)->vec3f {
    let settings=room[1037u];
    let count=u32(settings.y);
    if(count==0u){return vec3f(.0);}
    let localEye=eye();
    let d=-v;
    var luminous=vec3f(.0);
    for(var j=0u;j<count;j++){
        let id=u32(settings.x)+4u*j;
        let lamp=room[id];
        let q=localEye-lamp.xyz;
        let sep=dot(q,q);
        if(sep>lamp.w*lamp.w*7.9){continue;}
        let shape=room[id+2u];
        let axis=l03_at_head(room[id+3u],lamp.xyz);
        let slope=-axis.w;
        let radius=.57*shape.w;
        let lengthZ=lamp.w*.79;
        let ab=l03_at_interval(q,d,axis.xyz,slope,radius,lengthZ,dist);
        let extent=ab.y-ab.x;
        if(extent<.005){continue;}
        let color=room[id+1u];
        let step=extent*.25;
        let phase=.62+1.39*pow(max(.0,dot(axis.xyz,v)),4.);
        var total=.0;
        for(var k=0;k<4;k++){
            let t=ab.x+(f32(k)+.5)*step;
            let p=q+d*t;
            let z=dot(p,axis.xyz);
            let f=z*slope+radius;
            let r2=max(.0,dot(p,p)-z*z)/(f*f);
            let edge=(1.-smoothstep(.0,1.,r2));
            let axial=(1.-smoothstep(.21*lengthZ,lengthZ,z))/(7.+z*z);
            total+=edge*axial*smoothstep(.03,1.3,t);
        }
        let modulate=l03_at_level(lamp.xyz,axis)*select(1.,1.83,l03_level==21. && slope<.24);
        let energy=min(1.,color.w*.031)*modulate;
        luminous+=color.rgb*(phase*total*step*energy*settings.z*4.68);
    }
    return luminous;
}
fn l03_gd_section(xy:vec2f,z:i32,first:i32,lod:f32)->vec4f {
    let k=z&127;
    let tile=vec2f(f32(k&7),f32((k>>3u)&7));
    let guard=.525*exp2(ceil(lod));
    let local=clamp(fract(xy)*128.,vec2f(guard),vec2f(128.-guard));
    return textureSampleLevel(ap_plates,linear,(128.*tile+local)/1024.,first+(k>>6u),lod);
}
fn l03_gd_bank(p:vec3f,lod:f32,sediment:bool)->vec4f {
    let first=select(41,39,sediment);
    let z=p.z*128.-.5;
    let lo=i32(floor(z));
    let a=l03_gd_section(p.xy,lo,first,lod);
    let b=l03_gd_section(p.xy,lo+1,first,lod);
    return mix(a,b,fract(z));
}
fn l03_gd_bed(p:vec3f,frequency:vec3f,sediment:bool)->vec3f{
    let q=p*frequency;
    let incline=select(.214,.046,sediment);
    return q+vec3f(.209+q.y*.113,.174-q.x*.113,.019+incline*q.x-q.y*.059);
}
fn l03_dv_hall(p:vec3f)->f32{
    if(1u!=1u || u32(l03_level)!=7u){return .0;}
    let q=p-l03_DV_CENTER;
    return (1.-smoothstep(41.,57.,length(q.xy)))*smoothstep(-9.,-3.,q.z)*(1.-smoothstep(34.,48.,q.z));
}
fn l03_dv_rig(i:u32,t:f32)->mat3x3f{
    let base=f32(i)*.785398163;
    let signum=select(1.,-1.,(i&1u)!=0u);
    let angle=base+.257436*signum;
    let r=vec3f(cos(angle),sin(angle),.0);
    let s=vec3f(-r.y,r.x,.0);
    let mast=r*29.12+vec3f(.0,.0,8.802);
    let swing=sin(t*.583+base*3.);
    let bow=.35+.077*sin(t*.71-base*2.);
    let forward=normalize(-r+s*(.41*swing)+vec3f(.0,.0,-bow));
    let tone=mix(vec3f(.241,.48,1.26),vec3f(1.05,.293,.074),select(.0,.807,(i&2u)!=0u));
    return mat3x3f(mast,forward,tone);
}
fn l03_dv_beamway(v:vec3f,d:f32)->vec3f{
    let localEye=eye()-l03_DV_CENTER;
    let time=cam.now.w;
    var light=vec3f(.0);
    for(var i=0u;i<8u;i++){
        let rig=l03_dv_rig(i,time);
        let source=rig[0]-localEye;
        let axis=rig[1];
        let forward=dot(source,-v);
        let cosine=dot(v,axis);
        let k=max(.023,1.-cosine*cosine);
        let u0=dot(-source,axis);
        let dist=(forward-u0*cosine)/k;
        let mid=clamp(dist,.0,d);
        let along=clamp(u0-mid*cosine,.0,34.);
        let width=.327+along*.061;
        let toAxis=-source-v*mid-axis*along;
        let s=dot(toAxis,toAxis)/(width*width);
        let toLamp=-source-v*min(d,max(.0,forward));
        let halo=dot(toLamp,toLamp);
        let glare=exp(-.287*halo)*.098+exp(-1.85*halo)*.476;
        light+=rig[2]*glare*smoothstep(-.4,.74,d-forward);
        if(s<4.4){
            let view=smoothstep(.0,.74,d)*(.58+.42*abs(cosine));
            let envelope=(1.-smoothstep(17.,33.,along))*smoothstep(-.2,.84,along);
            let f=exp(-1.162*s)*view*envelope;
            light+=rig[2]*(f*.166/(sqrt(k)*(.886+along*.114)));
        }
    }
    return light;
}
fn l03_dv_sweep(q:vec3f,n:vec3f,v:vec3f,col:vec3f,rough:f32)->vec3f {
    var radiance=vec3f(.0);
    let t=cam.now.w;
    for(var i=0u;i<8u;i++){
        let rig=l03_dv_rig(i,t);
        let ray=q-rig[0];
        let axial=max(.0,dot(ray,rig[1]));
        let lateral=ray-rig[1]*axial;
        let width=.399+.099*axial;
        let dist=dot(lateral,lateral)/(width*width);
        if(dist>5.47 || axial<.01 || axial>34.){continue;}
        let l=-l03_st_axis(ray);
        let key=max(.0,dot(n,l));
        if(key<.01){continue;}
        let spread=sqrt(width);
        let lens=pow(max(.0,dot(n,l03_st_axis(l+v))),mix(132.,18.,rough));
        let wash=exp(-.967*dist)*(.97-.61*smoothstep(8.,32.,axial));
        let vis=l03_st_shadow(q+l03_DV_CENTER+n*.014,rig[0]+l03_DV_CENTER,vec4f(.0,.0,.0,.45),n,false,.82);
        radiance+=rig[2]*wash*vis*(col*key*1.43+lens*.68)/spread;
    }
    return radiance;
}
fn l03_dv_illumination(p:vec3f,n:vec3f,v:vec3f,col:vec3f,rough:f32,ao:f32,raw:vec3f)->vec3f {
    let hall=l03_dv_hall(p);
    if(hall<=.001){return raw;}
    let q=p-l03_DV_CENTER;
    let dist=length(q.xy);
    let radial=vec3f(q.xy/max(.01,dist),.0);
    let rim=pow(1.-clamp(dot(n,v),.0,1.),2.67);
    let bounce=smoothstep(14.,26.,dist)*(1.-smoothstep(30.,38.,dist))*(1.-smoothstep(-2.,12.,q.z));
    let flare=pow(max(.0,dot(reflect(-v,n),l03_st_axis(radial*sign(27.5-dist)-vec3f(.0,.0,.61)))),10.);
    let lava=vec3f(1.51,.241,.037)*bounce*(.433*col*(1.-.821*n.z)+.094*flare);
    let ceiling=smoothstep(.5,11.,q.z);
    let cool=vec3f(.077,.116,.382)*(.312+.763*ceiling);
    let blue=vec3f(.135,.371,.762);
    let shine=reflect(-v,n);
    let lightLine=pow(max(.0,1.-abs(shine.z-.267)),mix(62.,12.,rough));
    let farSide=pow(max(.0,.5+.5*dot(shine.xy,radial.xy)),3.);
    let sheen=blue*(.043+.129*farSide)*lightLine*(1.-.52*rough);
    let backRim=(cool+.338*blue)*rim*(.064+.311*smoothstep(-.12,.88,n.z));
    let result=raw*mix(vec3f(.716,.783,.912),vec3f(.407,.437,.625),ceiling);
    let diffuse=(cool*.292+blue*max(.0,-n.y)*.076)*col;
    var beams=vec3f(.0);
    if(2u>=2u && q.z<9.3 && dist<30.){beams=l03_dv_sweep(q,n,v,col,rough);}
    return mix(raw,result+ao*(lava+backRim+diffuse+sheen+beams),hall);
}
fn l03_dv_mist(scene:vec3f,pos:vec3f,v:vec3f,dist:f32)->vec3f {
    let w=l03_dv_hall(eye());
    if(w<=.001){return l03_ht_air(-v,dist,l03_ct_commute(-v,dist,scene));}
    let d=min(dist,87.);
    let f=(1.-exp(-.012*d))*smoothstep(.2,5.9,d);
    let hue=vec3f(.059,.025,.173);
    let mixAir=mix(scene,hue,.481*f);
    var beam=vec3f(.0);
    if(2u>=2u){beam=l03_dv_beamway(v,d);}
    return mix(scene,mixAir+beam,w);
}
fn l03_ct_hash(p:vec3f)->f32 {
    let a=fract(p*vec3f(.1031,.11369,.13787));
    let b=a+dot(a,a.yzx+19.19);
    return fract((b.x+b.y)*b.z);
}
fn l03_ct_honey(p:vec3f,phase:f32)->vec3f {
    let glowKind=l03_ct_hash(p);
    let tau=phase*.13+glowKind*37.;
    let morning=vec3f(1.013,.543,.164);
    let night=vec3f(.168,.613,1.016);
    let lamp=mix(morning,night,smoothstep(.734,.886,glowKind));
    return lamp*(.286+.419*glowKind+.06*(.5+.5*sin(tau)));
}
fn l03_ct_inside(xy:vec2f,dir:vec2f,cell:vec3f,foot:f32,bay:f32)->vec3f {
    let dv=select(vec2f(-1.),vec2f(1.),dir>=vec2f(.0))*max(abs(dir),vec2f(.0001));
    let hit=(sign(dv)-xy)/dv;
    let plane=min(min(abs(hit.x),abs(hit.y)),bay);
    let wall=xy+dir*plane;
    let back=vec2f(select(wall.x,2.*plane-1.,abs(wall.x)>.995),
        select(wall.y,2.*plane-1.,abs(wall.y)>.995));
    let id=l03_ct_hash(cell);
    let ceiling=smoothstep(.75,1.,wall.y);
    let crossbar=max(.0,1.-smoothstep(.017,.051+foot,abs(back.x)));
    let cornice=smoothstep(.841,.957,abs(back.y));
    let shadow=clamp(.736+.17*wall.y-.16*max(.0,-wall.x),.084,1.);
    let cut=fract(6.7*id);
    let dark=vec3f(.018,.031,.071);
    let lamp=l03_ct_honey(cell,cam.now.w);
    let warm=smoothstep(.23,.36,cut);
    let hardware=max(crossbar,cornice);
    let lampShift=vec2f(.4*sin(id*77.),.641);
    let spotlight=exp(-6.47*dot(back-lampShift,back-lampShift));
    let bands=1.-smoothstep(.33,.51,abs(fract(back.x*2.7+.35)-.5));
    let dist=1.-smoothstep(.065,.34,foot);
    let trim=mix(1.,.876+.137*bands-.377*hardware,dist);
    let inside=dark+lamp*warm*shadow*(.49+.839*spotlight+.427*ceiling)*trim;
    let curtain=abs((xy+dir*(plane*.327)).x-.25*id);
    let blocking=smoothstep(.7,.852,curtain)*dist;
    return inside*(1.-blocking*.488);
}
fn l03_ct_body(o:vec3f,d:vec3f,size:vec3f,epsilon:f32)->vec4f {
    let v=d/size;
    let a=o/size;
    let ii=1./max(1.e-7,dot(v,v));
    let closest=-ii*dot(a,v);
    let at=a+closest*v;
    let miss=dot(at,at);
    let coverage=1.-smoothstep(1.-epsilon,1.+epsilon,miss);
    let normal=l03_st_axis((at-v*sqrt(max(.0,(1.-miss)*ii)))/size);
    return vec4f(normal,coverage);
}
fn l03_ct_taxi(localEye:vec3f,dir:vec3f,base:vec3f,tangent:vec3f,balance:f32,range:f32,
           id:f32,scene:vec3f,bus:bool)->vec3f {
    let crossway=vec3f(-tangent.y,tangent.x,.0);
    let bank=mat3x3f(tangent,crossway,vec3f(.0,.0,1.));
    let shift=localEye+dir*range-base;
    let o=shift*bank;
    let d=dir*bank;
    let seed=l03_ct_hash(vec3f(id,balance,4.87));
    let size=select(.827+.379*seed,1.35,bus);
    let hull=vec3f(select(2.51,3.83,bus),1.01,.538)*size;
    let e=min(.641,.031+.00128*range);
    let a=l03_ct_body(o,d,hull,e);
    let cabin=vec3f(select(.27,-.157,bus),.0,.307)*size;
    let bubble=l03_ct_body(o-cabin,d,hull*vec3f(.713,.728,.991),e);
    let color=mix(vec3f(.135,.21,.291),vec3f(.633,.247,.056),smoothstep(.451,.529,seed));
    let paint=mix(color,vec3f(.861,.753,.566),smoothstep(.72,.754,seed));
    let lamp=vec3f(.153,.694,1.47);
    let key=room[1028];
    let direct=room[1029].rgb;
    let normal=bank*a.xyz;
    let top=bank*bubble.xyz;
    let spec=pow(clamp(dot(normal,l03_st_axis(key.xyz-dir)),.0,1.),62.);
    let varnish=l03_at_open(reflect(dir,normal))*.27;
    let diffuse=(.157+.44*max(.0,normal.z))*paint+.139*l03_at_open(normal);
    let lit=diffuse+varnish+direct*(spec+.719*paint*max(.0,dot(key.xyz,normal)));
    let glass=mix(vec3f(.013,.046,.078),vec3f(.324,.764,1.16),.6*pow(max(.0,top.z),5.));
    let slats=1.-smoothstep(.269,.483,abs(fract(bubble.x*7.)-.5));
    let side=mix(vec3f(.0),vec3f(1.34,.739,.274),select(.0,slats,bus));
    let front=smoothstep(.71,.99,a.x);
    let rim=vec3f(.667,.83,1.33)*front*(1.-smoothstep(.131,.41,abs(a.z)));
    let visible=bubble.w*smoothstep(-.477,.032,bubble.z);
    let skin=mix(lit+rim,glass+side*(1.-smoothstep(.157,.661,top.z)),visible);
    let surface=max(a.w,visible);
    let air=room[1032].rgb;
    let depth=clamp(1.-exp2(-range*.0068),.05,.857);
    let painted=mix(skin,air,depth);
    let nozzle=o+vec3f(.873*hull.x,.0,.087*size);
    let laneSign=select(-1.,1.,d.y>=.0);
    let wake=nozzle+vec3f(.0,laneSign*.31*size,.0);
    let trail=l03_ct_body(wake+vec3f(1.067*size,.0,.0),d,size*vec3f(2.641,.161,.129),e*1.52).w;
    let hot=exp2(-3.7*dot(cross(nozzle,d),cross(nozzle,d))/(size*size));
    let radiance=mix(lamp,vec3f(1.87,.493,.16),smoothstep(.67,.873,seed));
    let halo=radiance*(.391*trail+hot*.931)*(.771-.613*depth);
    return mix(scene,painted,surface)+halo;
}
fn l03_ct_orbit(localEye:vec3f,ray:vec3f,limit:f32,src:vec3f,ring:vec4f,course:vec4f)->vec3f {
    let r=ring.w;
    let xy=localEye.xy-ring.xy;
    let f=dot(xy,xy);
    let level=ring.z;
    if(f>r*r*.87 || abs(ray.z)>.91 || limit<32.){return src;}
    let v=ray.xy;
    let m=dot(xy,v);
    let n=dot(v,v);
    let t=(sqrt(max(.0,m*m+(r*r-f)*n))-m)/n;
    if(t>limit+5. || t<27.){return src;}
    let p=localEye+ray*t;
    let slope=p.z-level;
    if(abs(slope)>course.w+12.3){return src;}
    let tau=6.283185307;
    let a=atan2(p.y-ring.y,p.x-ring.x)/tau;
    let drift=course.x*cam.now.w/600.;
    let spacing=course.y;
    let j=round((a-drift)*spacing);
    let id=fract(j/spacing+.003);
    let jitter=l03_ct_hash(vec3f(floor(id*spacing),course.z,.337));
    let u=drift+(j+(jitter-.5)*.394)/spacing;
    let dist=abs(fract(a-u+.5)-.5)*tau*r;
    if(dist>15.9){return src;}
    let heading=vec3f(cos(tau*u),sin(tau*u),.0);
    let bus=jitter>.831;
    let baseline=course.w*(jitter-.547)+.811*sin(18.84956*u+course.z);
    let c=ring.xyz+heading*r+vec3f(.0,.0,baseline);
    let tangent=vec3f(-heading.y,heading.x,.0)*sign(course.x);
    let reach=dot(c-localEye,ray);
    if(reach>limit || abs(slope-baseline)>8.1){return src;}
    let taxi=l03_ct_taxi(localEye,ray,c,tangent,course.z,reach,floor(id*spacing),src,bus);
    return mix(src,taxi,smoothstep(29.,56.,reach)*(1.-smoothstep(.48,.86,f/(r*r))));
}
fn l03_ct_commute(ray:vec3f,limit:f32,src:vec3f)->vec3f {
    if(!l03_taxis || limit<29. || 1u!=1u || 0.>.0 || 2u<2u){return src;}
    let l=u32(l03_level);
    let localEye=eye();
    var c=vec3f(.0);
    switch l {
        case 44u,54u:{c=vec3f(754.,354.,393.);}
        case 4u,49u:{c=select(vec3f(379.,286.,139.),vec3f(473.,861.,157.),localEye.y>554.);}
        case 16u:{c=vec3f(447.,429.,92.);}
        case 26u:{c=vec3f(785.,307.,392.);}
        case 14u:{c=vec3f(223.,413.,227.);}
        case 10u:{c=vec3f(226.,219.,173.);}
        case 12u:{c=vec3f(280.,312.,143.);}
        default:{return src;}
    }
    let far=l03_ct_orbit(localEye,ray,limit,src,vec4f(c-vec3f(25.,-63.,4.),251.),vec4f(8.,24.,1.66,21.));
    let mid=l03_ct_orbit(localEye,ray,limit,far,vec4f(c,175.),vec4f(-14.,18.,4.7,14.771));
    return l03_ct_orbit(localEye,ray,limit,mid,vec4f(c-vec3f(-6.,11.,11.9),112.),vec4f(17.,11.,3.2,8.14));
}
fn l03_ht_vapor(q:vec3f,lod:f32)->vec4f {
    let z=q.z*128.-.5;
    let lo=i32(floor(z));
    let a=l03_gd_section(q.xy,lo,43,lod);
    let b=l03_gd_section(q.xy,lo+1,43,lod);
    return mix(a,b,fract(z));
}
fn l03_ht_air(ray:vec3f,limit:f32,src:vec3f)->vec3f{
    if(limit<1.6 || 1u!=1u || u32(l03_level)!=2u ||
       0.>.0 || 2u<2u || textureNumLayers(ap_plates)<45u){return src;}
    let localEye=eye();
    let above=localEye.z>186.;
    let reach=min(limit,select(52.,114.,above));
    let sun=l03_st_axis(room[1028].xyz+vec3f(.0,.0,.207));
    let drift=cam.now.w*vec3f(.0017,-.0021,.00085);
    let dusk=select(vec3f(.026,.214,.202),vec3f(.143,.267,.229),above);
    let source=select(vec3f(.293,.561,.472),vec3f(1.184,.951,.473),above);
    var beam=.0;
    var fog=.0;
    let step=reach/6.;
    for(var k=0;k<6;k++){
        let hit=localEye+ray*((f32(k)+.51)*step);
        let height=hit.z-select(29.,316.4,above);
        let air=l03_ht_vapor(hit*vec3f(.017,.017,.041)+drift,1.69);
        let ribbon=.4+.6*smoothstep(.233,.761,air.x+.234*(air.y-.519));
        let thickness=.21+.71*(1.-smoothstep(-2.,select(19.,23.,above),height+air.y*3.11));
        let cloud=ribbon*thickness;
        let canopy=hit.xy-sun.xy*height/max(.36,sun.z);
        let field=l03_ht_vapor(vec3f(canopy*.031,.13)+drift*.366,.9);
        let gap=smoothstep(.56,.727,.762*field.x+.238*field.g);
        fog+=cloud;
        beam+=gap*(.281+cloud)*(.753+.247*ribbon);
    }
    let effect=1.-exp2(-step*fog*select(.035,.019,above));
    let haze=mix(src,dusk,.48*effect);
    let front=clamp(dot(ray,sun),.0,1.);
    let streak=step*beam*select(.0053,.0032,above);
    return haze+source*min(.31,streak)*(.27+.91*front*front);
}
// The host already has the static room at mask 1. The underlying raster
// surface remains the depth owner, as in Studio at_resolve.
// The level's own scenery within 60 m that way; far rocks between do not count.
fn l03_walled(p:vec3f,way:vec3f)->bool {
    var begin=.05;
    for(var k=0;k<6;k++){
        var rq:ray_query;
        rayQueryInitialize(&rq,world,RayDesc(1u,1u,begin,60.,p,way));
        rayQueryProceed(&rq);
        let hit=rayQueryGetCommittedIntersection(&rq);
        if(hit.kind==0u){return false;}
        if(hit.instance_custom_data!=0u || (attr[hit.primitive_index].w&2048u)==0u){return true;}
        begin=hit.t+.02;
    }
    return true;
}
// A far rock of ours that runs on into a cave or a room of the level hangs there from the ceiling; the original has nothing there (a player
// saw it dissolve before the camera, map 9). Under a roof and shut in on three sides: not painted. Under a bridge it stays.
fn l03_indoors(p:vec3f)->bool {
    if(!l03_walled(p,vec3f(.013,.017,.99977))){return false;}
    var n=0;
    if(l03_walled(p,vec3f(.99977,.017,.013))){n++;}
    if(l03_walled(p,vec3f(-.99977,.013,.017))){n++;}
    if(l03_walled(p,vec3f(.013,.99977,.017))){n++;}
    if(l03_walled(p,vec3f(.017,-.99977,.013))){n++;}
    return n>2;
}
fn l03_primary(px:vec2i,k:f32)->vec4f {
    let z=dist(px);
    if(k<0. || textureLoad(depth,px,0)<=0.){return vec4f(0.);}
    let delta=dir(px)*z;
    let farPlane=length(delta);
    if(farPlane<.48 || (tagged(textureLoad(gb,px,0).w&4095u,128u) && farPlane<=10.)){return vec4f(0.);}
    let reach=select(371.,572.,l03_level==16. || l03_level==26. || l03_level==44. || l03_level==54.);
    // Distant facade triangles may already own the raster depth. Include
    // equal-depth hits so their authored window lights survive the merge.
    // Only the scenery that owns the surface may win a coplanar tie.
    let posed=tagged(textureLoad(gb,px,0).w&4095u,128u);
    let tolerance=max(.0001,farPlane*.000002);
    let limit=min(reach+1.,farPlane+select(tolerance,-tolerance,posed));
    let ray=normalize(delta);
    var rq:ray_query;
    rayQueryInitialize(&rq,world,RayDesc(1u,1u,.027,limit,eye(),ray));
    rayQueryProceed(&rq);
    let hit=rayQueryGetCommittedIntersection(&rq);
    if(hit.kind==0u || hit.instance_custom_data!=0u || hit.t<.453 || hit.t>reach){return vec4f(0.);}
    let b=attr[hit.primitive_index];
    if((b.w&2048u)==0u){return vec4f(0.);}
    if(!l03_rocks_indoors && (b.w&1024u)==0u && l03_indoors(eye()+ray*hit.t)){return vec4f(0.);}
    l03_st_pixel=vec2f(px)+.5;
    let color=crest_gd_crest(eye()+ray*hit.t,-ray,hit.t,b,hit.barycentrics,l03_st_pixel);
    let gain=select(smoothstep(8.,16.,hit.t),smoothstep(.45,1.3,hit.t),(b.w&1024u)!=0u)*(1.-smoothstep(.71*reach,reach,hit.t));
    return vec4f(color,-gain);
}

// High preset. Return linear light so the host applies the shoulder once.
struct CrestMaterial {
    base:vec3f, emit:vec3f, n:vec3f, rough:f32, metallic:f32, ao:f32,
    coat:f32, fuzz:f32, actor:f32, deck:f32,
}
fn crest_st_decode(c:vec3f)->vec3f {return c*c*(.79+.21*c);}
fn crest_gd_reach(g:vec3f,v:vec3f,start:vec3f,freq:vec3f,lod:f32,layer:bool,meters:f32)->vec3f {
    let nv=clamp(dot(v,g),.0,1.);
    let plane=(v-nv*g)/max(.19,nv);
    let across=plane*meters;
    let steps=i32(mix(13.,6.,nv));
    let inv=1./f32(steps);
    var height=.918;
    var pen=height-l03_gd_bank(l03_gd_bed(start+across*(height-.54),freq,layer),lod,layer).a;
    for(var k=0;k<steps;k++){
        if(pen<=.0){break;}
        let h=height-inv;
        let delta=h-l03_gd_bank(l03_gd_bed(start+across*(h-.54),freq,layer),lod,layer).a;
        if(delta<=.0){
            height-=inv*pen/max(.0001,pen-delta);
            break;
        }
        height=h;
        pen=delta;
    }
    return start+across*(height-.54);
}
fn crest_at_tile(tile:vec4f,uv:vec2f,lod:f32)->vec4f {
    // Mips share exactly the same normalised tile rectangle, sampled with a half-texel inset.
    let top=max(.0,log2(max(1.,tile.z*512.))-2.);
    let level=clamp(lod,.0,top);
    let rim=min(.375,.52*exp2(ceil(level))/(max(1.,tile.z*512.)));
    let position=tile.xy+clamp(fract(uv),vec2f(rim),vec2f(1.-rim))*tile.z;
    return textureSampleLevel(atlas,linear,position,i32(tile.w),level);
}
fn crest_at_tag(row:u32)->u32 {
    let addr=1040u+row*5u;
    return select(1040u,addr,f32(row)<room[1036u].x);
}
fn crest_gd_cliff_color(w:vec3f,g:vec3f,row:u32,distanceToEye:f32)->vec3f {
    let cutout=room[crest_at_tag(row)+4u];
    let span=vec3f(.057,.057,.042);
    let uvA=w.xz*span.xz;
    let uvB=w.yz*span.yz;
    let side=abs(g.x)/(abs(g.x)+abs(g.y)+.001);
    let lod=clamp(1.38+log2(1.+distanceToEye*.029),1.2,5.23);
    let a=crest_at_tile(cutout,uvA,lod);
    let b=crest_at_tile(cutout,uvB,lod);
    let color=mix(a.rgb,b.rgb,side);
    return crest_st_decode(color);
}
fn crest_gd_crest(p:vec3f,v:vec3f,d:f32,a:vec4u,weight:vec2f,pixel:vec2f)->vec3f{
    if((a.w&1024u)!=0u){return l03_dv_stands(p,v,d,a,weight,pixel);}
    let id=a.w&2047u;
    let tag=crest_at_tag(id);
    let code=u32(room[tag+2u].z);
    let w=vec3f(1.-weight.x-weight.y,weight);
    let g=l03_st_geom(l03_st_octahedron(a.w),v);
    let n=l03_st_octahedron(a.x)*w.x+l03_st_octahedron(a.y)*w.y+l03_st_octahedron(a.z)*w.z;
    let shade=f32(a.z&4095u)/4095.;
    let axis=l03_st_octahedron(((a.x&1023u)<<12u)|((a.y&1023u)<<22u));
    let soft=l03_st_select(g,n,v);
    let normal=l03_st_axis(mix(g,soft,.69));
    let steep=code==16u;
    let along=p-axis*dot(p,axis);
    let point=select(p,along*.916+dot(p,axis)*.084*axis,steep);
    let vein=l03_gd_bank(point*.1907,clamp(log2(1.+d*.0054),.0,2.),false);
    let plate=l03_gd_bank(point*.36,clamp(log2(1.+d*.0082),.0,2.),false);
    let speck=l03_gd_bank(point*.711,clamp(log2(1.+d*.012),.0,3.),false);
    let groove=(vein.w-.5)*1.62+(plate.w-.5)*.81+(speck.w-.5)*.57;
    let scale=clamp(1.+groove*select(.55,1.08,steep),.537,1.612);
    let grains=vec2f(plate.w*3.13+vein.w*.987,speck.w*2.52+vein.w);
    let pigment=clamp(.45*groove+.42*sin(grains.x)+.31*cos(grains.y*1.68),-.41,.46);
    let fleck=vec3f(.15,.077,-.063)*pigment;
    let stone=crest_gd_cliff_color(point,normal,id,d)*scale*(1.+fleck);
    let hue=room[1034].rgb;
    let rim=pow(1.-clamp(dot(normal,v),.0,1.),2.);
    var src=crest_st_default(stone,normal);
    src.metallic=.0;
    src.rough=.72;
    let high=max(.0,g.z);
    let tone=mix(vec3f(.877,.87,.932),vec3f(1.078,1.037,.984),high);
    src.base*=tone*(.74+.418*shade);
    let lod=clamp(log2(1.+d*.018),.0,4.);
    var m=crest_gd_coat(p,g,v,src,code,1.,1.,lod,true);
    let cut=vein.rgb-.5+(plate.rgb-.5)*.63+(speck.rgb-.5)*.34;
    let split=cut-axis*dot(axis,cut);
    let knoll=l03_st_axis(m.n-split*select(.94,2.1,steep));
    m.n=l03_st_axis(knoll+v*max(.0,.069-dot(v,knoll)));
    m.base*=mix(vec3f(.938,.928,.973),vec3f(1.196,1.15,1.213),select(.14,.81,steep));
    let key=room[1028];
    let direction=key.xyz;
    let direct=room[1029].rgb;
    let keyFacing=clamp((dot(m.n,direction)+.093)*.915,.0,1.);
    let diffuse=l03_at_irradiance(p,m.n);
    let facing=dot(g,direction);
    var penumbra=.0;
    if(facing>.0 && keyFacing>.011){
        penumbra=l03_st_clear(p+g*.037,direction*617.,.01,1u);
    }
    let bounce=diffuse.rgb*room[1035].x;
    let contact=(.79+.21*diffuse.a)*m.ao;
    let sky=l03_at_open(m.n);
    let fill=bounce+vec3f(.238)+sky*.194+vec3f(.151,.128,.09)*shade;
    let sun=direct*(key.w*keyFacing*penumbra);
    let dust=clamp(shade-.061,.0,1.);
    let glint=m.base*hue*rim*(.173+.54*dust);
    let lit=m.base*(sun+fill)*contact+glint+m.emit;
    return l03_at_atmosphere(p,v,d,pixel,lit*room[1030u].w);
}
fn crest_st_default(albedo:vec3f,n:vec3f)->CrestMaterial {
    return CrestMaterial(albedo,vec3f(0.),n,.5,.12,1.,0.,0.,0.,0.);
}
fn crest_gd_coat(p:vec3f,g:vec3f,v:vec3f,src:CrestMaterial,code:u32,pitch:f32,weight:f32,lod:f32,ray:bool)->CrestMaterial {
    var m=src;
    let dust=code==12u;
    let ice=code==8u;
    let lava=code==15u;
    let turf=code==13u;
    let sand=dust || lava;
    let layer=select(vec3f(.081,.081,.087),vec3f(.073,.073,.093),sand);
    let freq=layer*pitch;
    let dist=distance(eye(),p);
    let quality=2u;
    let fade=1.-smoothstep(12.,35.,dist);
    var pt=p;
    if(!ray && quality>1u && fade>.0 && lod<2.1){
        pt=crest_gd_reach(g,v,p,freq,lod,sand,fade*select(.345,.437,quality>2u)*weight/pitch);
    }
    let pos=l03_gd_bed(pt,freq,sand);
    let rock=l03_gd_bank(pos,lod,sand);
    let block=l03_gd_bank(pos*vec3f(.358,.358,.523)+vec3f(.14,.66,.923),max(.0,lod-1.),false);
    var flakes=vec4f(.5);
    let far=1.-smoothstep(18.,73.,dist);
    if(far>.0){
        flakes=l03_gd_bank(pos*vec3f(2.67,2.67,3.83)+vec3f(.63,.097,.823),min(4.,lod+.68),sand);
    }
    let range=select(.873,1.14,dust);
    let edge=block.w-.5;
    let datum=rock.w-.5;
    let grit=flakes.w-.5;
    let erosion=clamp(range*(1.67*datum+1.4*edge+.63*grit*far),-.57,.66);
    let shadow=smoothstep(.031,.297,-erosion);
    let ledge=smoothstep(.064,.418,erosion);
    let slope=(rock.xyz-.5)+.809*(block.xyz-.5)+.51*far*(flakes.xyz-.5);
    let rough=slope*freq*select(27.,17.,ice)/pitch;
    let tangent=rough-g*dot(rough,g);
    let shape=tangent/max(1.,length(tangent)/1.31);
    let tail=smoothstep(.0,.312,dot(g,v));
    let shade=weight*(.68+.32*tail)*mix(1.,.51,smoothstep(34.,142.,dist));
    let n=l03_st_axis(m.n-shape*shade);
    m.n=l03_st_axis(n+max(.0,.071-dot(n,v))*v);
    let albedo=m.base;
    let high=mix(vec3f(1.091,1.051,1.016),vec3f(1.17,1.08,.942),select(.24,.91,sand));
    let deep=select(vec3f(.818,.924,1.089),vec3f(.872,.831,.879),sand);
    let tone=mix(vec3f(1.),deep,shadow)*mix(vec3f(1.),high,ledge);
    m.base*=mix(vec3f(1.),tone*(1.+.82*erosion),shade);
    m.base*=mix(1.,.817,smoothstep(12.,56.,dist)*weight);
    let band=clamp(.19+datum*1.72+edge,.0,1.);
    m.rough=clamp(m.rough+(.126*(.41-band)+.033*grit)*shade,.165,.926);
    m.ao*=1.-.236*shadow*shade;
    if(ice){
        let sparkle=smoothstep(.11,.4,dot(m.n-g,room[1028].xyz));
        let frost=.64*ledge+.311*band;
        let glass=mix(vec3f(.57,.831,1.162),vec3f(1.11,1.141,1.18),frost);
        m.base*=mix(vec3f(1.),glass,shade*.81);
        m.emit+=vec3f(.075,.217,.254)*(frost*.241+sparkle*.31)*shade;
        m.coat+=.142*shade;
        m.rough=mix(m.rough,.131+.45*frost,.59*shade);
    }
    if(turf || (room[1033].z>.65 && !ice)){
        let moss=smoothstep(.063,.411,edge-datum*.47+.52*grit+.18*m.n.z);
        let color=mix(vec3f(.413,.796,.216),vec3f(.792,1.217,.29),band);
        let lime=l03_st_y(albedo)*color;
        m.base=mix(m.base,lime,shade*moss*select(.48,.723,turf));
        m.fuzz+=.123*moss*shade;
    }
    return m;
}
