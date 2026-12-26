// Ordered lakes retain the underlying animated colour, flashes and silhouette.
// The macro wave bends every shorter wave with it. The shorter train loses
// contrast continuously as it approaches the pixel footprint.
struct BaySurface {
    slope:vec2f,
    crest:f32,
    lace:f32,
    transmission:f32,
}
fn baySurface(p:vec2f,phase:f32,view:vec3f,z:f32,depth:f32)->BaySurface {
    let wind=vec2f(.828,.561);
    let sideways=vec2f(-wind.y,wind.x);
    let q=vec2f(dot(p,wind),dot(p,sideways));
    let footprint=abs(z)*cam.r.w/(1280.*max(.14,abs(view.z)));
    let slow=1.-smoothstep(.21,.98,footprint);
    let mid=1.-smoothstep(.076,.31,footprint);
    let fast=1.-smoothstep(.022,.11,footprint);
    let mainPhase=1.44*q.x+.31*q.y-phase*1.72;
    let a=sin(mainPhase)*slow;
    let back=2.79*q.y-.84*q.x+phase*2.35+.82*a;
    let b=sin(back)*mid;
    let bend=sin(.61*q.y+.37*phase-.79*a);
    let corner=5.39*q.x+1.62*q.y-phase*3.13+1.45*b+.79*bend;
    let c=cos(corner)*mid;
    let line=12.83*q.y+2.42*q.x+phase*4.92+1.82*c+.63*a;
    let detail=sin(line)*fast;
    let crest=.81*a+.45*b+.34*c;
    let streak=smoothstep(.57,1.26,crest)*(.5+.5*detail);
    let swash=smoothstep(.02,.84,depth);
    let du=.035*cos(mainPhase)*slow+.027*c+.012*detail;
    let dv=.024*cos(back)*mid+.011*detail*bend;
    // Narrow tension ripples ride the broad drift. Irregular broken
    // caustics focus through the two trains instead of a uniform sine grid.
    let scale=1.-smoothstep(.013,.083,footprint);
    let wave=7.17*q.x-2.66*q.y-2.34*phase+1.63*b+.57*c;
    let across=4.4*q.x+8.67*q.y-4.1*phase+.69*a+.44*detail;
    let fronts=sin(wave)+.68*cos(across);
    let micro=sin(21.3*q.x+14.76*q.y-6.7*phase+1.93*fronts);
    let hair=cos(17.6*q.y-2.68*q.x-3.71*phase+.64*micro-1.6*fronts);
    let glaze=wind*(.011*fronts+.009*micro*scale)+sideways*(.013*hair+.012*detail);
    let slope=(wind*du+sideways*dv+glaze*fast)*(.65+.35*swash);
    let caustic=1.-smoothstep(.012,.19+footprint,abs(c+.42*b+.32*detail));
    let trans=1.+.072*a+.041*c+(.19*caustic-.031)*mid*exp(-depth*.78);
    let neck=1.-smoothstep(.048,.285+footprint,abs(fronts+.165*hair));
    let filament=neck*(.29+.71*smoothstep(-.43,.67,hair+.39*micro));
    let focus=.218*filament*fast*exp(-depth*.57);
    let rim=(1.-smoothstep(.0,.32,depth))*(.4+.28*fronts+.23*hair)*mid;
    return BaySurface(slope,crest,streak*.67+rim*.59+.64*filament*fast*streak,trans+focus);
}
