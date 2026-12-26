// Every invocation owns one pixel. Adjacent pixels never read this slot.
// The complete key includes the distance used to limit local shadow rays.
// Keep the incident values in f32. No past normals or colours are filtered.
struct LcEntry {a:vec4u,b:vec4u}
@group(0) @binding(29) var<storage,read_write> lcSurface:array<LcEntry>;
@group(0) @binding(30) var<storage,read_write> lcMaterial:array<LcEntry>;
@group(0) @binding(31) var<storage,read_write> lcIncident:array<LcEntry>;
var<private> lcSafe:bool=false;
fn lcEqual(a:LcEntry,b:LcEntry)->bool{
 return all(a.a==b.a) && all(a.b==b.b);
}
fn lcLights(p:vec2i,pos:vec3f,n:vec3f,v:vec3f,base:vec3f,rough:f32,finish:f32,metal:f32,actors:bool)->Incident{
 let seed=select(grPhase(p),-1.,actors);
 let anchor=grAnchor();
 let still=cam.prev.w>0. && all(cam.now.yz==cam.prev.yz) && all(cam.eye.xyz==cam.params[7].xyz)
   && all(cam.r==cam.params[8]) && all(cam.u.xyz==cam.params[9].xyz) && all(cam.f.xyz==cam.params[10].xyz);
 if(actors || !still || !all(abs(anchor)<vec3f(2047.)) || any(abs(pos)>vec3f(4096.))){
    return lamps(pos,n,v,base,rough,finish,metal,seed);
 }
 // Any two anchors in this cell are closer than .109 world units.
 // Projected segment parameter moves at most .109/max(length(ray),.01).
 // The grLamp eligibility test reserves .13 for each moving endpoint and
 // expands its radius by that parameter change times the light width.
 // Anything close to the test boundary, including every actual moving
 // shadow, runs the regular ray queries and never enters the cache.
 let cell=vec3u(floor(anchor*16.)+vec3f(32768.));
 let tag=vec2u(cell.x|(cell.y<<16u),cell.z|65536u);
 let loc=u32(p.x)+u32(p.y)*2560u;
 let a=LcEntry(bitcast<vec4u>(vec4f(pos,distance(pos,eye()))),bitcast<vec4u>(vec4f(n,rough)));
 let b=LcEntry(bitcast<vec4u>(vec4f(v,metal)),bitcast<vec4u>(vec4f(base,finish)));
 let data=lcIncident[loc];
 if(all(vec2u(data.a.w,data.b.w)==tag) && lcEqual(lcSurface[loc],a) && lcEqual(lcMaterial[loc],b)){
    return Incident(bitcast<vec3f>(data.a.xyz),bitcast<vec3f>(data.b.xyz));
 }
 lcSafe=true;
 let value=lamps(pos,n,v,base,rough,finish,metal,seed);
 if(lcSafe){
    lcSurface[loc]=a;
    lcMaterial[loc]=b;
    lcIncident[loc]=LcEntry(vec4u(bitcast<vec3u>(value.diffuse),tag.x),vec4u(bitcast<vec3u>(value.specular),tag.y));
 }
 return value;
}
