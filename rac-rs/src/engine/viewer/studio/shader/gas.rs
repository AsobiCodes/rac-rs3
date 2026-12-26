//! The effect palette (`particles.wgsl`, fn `ap_mix`) knows many of the game's effect pictures and draws a richer one of ours in their
//! place. For smoke and gas that goes wrong: the game lays up to twenty of these sprites on one spot, and ours, a round billow that
//! ignores the game's own picture, adds up to a filled ball with a clear rim.
//! So glowing smoke, and strongly blue or green gas, are drawn with the game's own picture, colour, depth fade and blend. Fire, shots,
//! sparks, rings and dark smoke keep ours. The flame pictures (26, 30, 31) stay ours in every tint: the Shock Blaster's approved muzzle
//! flame is made of blue ones.
//! A burning fire (picture 30 in its own white tint: burners, torches, burning enemies) takes its yellow heart and its height from the
//! game's picture, with our flames in it; its orange puffs (tinted smoke that is not added) are the game's too: ours painted a dark rim
//! round each. Patched here and not in the file, so that every installed look folder gets it.

const AFTER: &str = "let cloud=k==9u || k==8u;";
const OWN: &str = r#"
    if(effect && additive && (k==8u || k==9u || k==29u || (max(tint.g,tint.b)>3.*tint.r && (k==12u || k==15u || k==16u || k==17u || k==52u || k==55u)))) {
        let own=clamp(source,vec4f(.0),vec4f(2.));
        return SoftOut(own,vec4f(.0,.0,.0,min(1.,st_max(own.rgb)*own.a)));
    }
    if(effect && !additive && (k==8u || k==9u || k==29u) && tint.r>.12 && tint.r>1.6*tint.b) {
        return SoftOut(min(c,vec4f(1.)),vec4f(.0,.0,.0,clamp(c.a,0.,1.)));
    }
    if(effect && additive && k==30u && maxc>.5 && min(tint.r,min(tint.g,tint.b))>.8*maxc && textureNumLayers(ap_plates)>=65u) {
        let close=size/max(distance(i.w,u.eye.xyz),.001);
        let down=select(vec2f(.0,1.),dy/max(length(dy),1.e-7),dot(dy,dy)>1.e-12);
        let ours=fxGas(xy,down,t,phase,lod,dye,amp,k,close).glow.rgb/max(soft.p.w,1.e-4);
        return sc_glow(ours*.4+mass*vec3f(1.4,1.65,1.25));
    }"#;

pub(super) fn own_picture(mut effect: String) -> String {
	match effect.find(AFTER) {
		Some(p) => effect.insert_str(p + AFTER.len(), OWN),
		None => eprintln!("studio: the effect palette has no place for the game's own smoke (particles.wgsl)"),
	}
	effect
}
