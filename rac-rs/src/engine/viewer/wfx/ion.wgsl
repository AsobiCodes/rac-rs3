// Integrate an emissive, turbulent shell through a sphere. Only animated
// charge cards run this path. Ribbon, smoke and explosion books stay intact.
fn wfx_ion(uv: vec2f, body: vec4f, seconds: f32) -> vec4f {
    let xy = (uv - vec2f(0.5)) * 2.0;
    let r2 = dot(xy,xy);
    let halfPath = sqrt(max(0.0,1.0-r2));
    let ph = seconds * 5.2;
    var mist = 0.0;
    var vein = 0.0;
    for (var j=0; j<4; j=j+1) {
        let p = vec3f(xy,halfPath*(0.5*f32(j)-0.75));
        let bend = sin(6.7*p.yzx+vec3f(ph,-ph,0.56*ph));
        let q = p+0.096*bend;
        let shell = length(q)-0.62;
        let curl = dot(sin(q*9.0+vec3f(-ph,ph,0.7*ph)),vec3f(0.36,0.27,0.37));
        mist += exp2(-18.0*shell*shell)*(0.55+0.42*curl);
        let filament = shell+0.18*curl;
        vein += exp2(-420.0*filament*filament);
    }
    let rim = halfPath*(0.13*mist+0.22*vein);
    let centre = exp2(-14.0*r2);
    let mask = (1.0-smoothstep(0.72,1.0,r2));
    return vec4f(body.rgb*0.68+vec3f(0.24+rim+centre), mask*min(1.0,body.a*0.72+rim+centre));
}
