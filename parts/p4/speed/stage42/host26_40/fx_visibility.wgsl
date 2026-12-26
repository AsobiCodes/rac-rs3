// A shot uses the segment point which supplied its irradiance. Bias the
// receiver, not the length of the entire light, so a thin wall still blocks it.
// World geometry and current posed geometry occupy visibility bits 1 and 2.
fn fxBlocked(pos:vec3f,n:vec3f,w:vec3f,width:f32)->bool {
    let push=n*clamp(.004+length(w)*.001,.004,.014);
    let path=w-push;
    let dist=length(path);
    let end=dist-clamp(.045*width,.006,.036);
    if end<=.003 {return false;}
    var blocker:ray_query;
    rayQueryInitialize(&blocker,world,RayDesc(5u,3u,.002,end,pos+push,path/dist));
    rayQueryProceed(&blocker);
    return rayQueryGetCommittedIntersection(&blocker).kind!=0u;
}
