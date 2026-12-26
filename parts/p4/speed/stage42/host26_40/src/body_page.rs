//! [P85 BODY-MAT] One branch in `actorCoat`, all lighting programs (`surface_contract::apply`). No program, binding or uniform is added.
//! [P86 BODY-MAT] Style 50 = weapon, 51 = figure. A weapon's page surface gets the light of a weapon's fixed finish (1.0 packs): the same
//! scale for reflected light and mirror, the same fill. Before, it had the scale of a character's body: .46 instead of .79 (.35 / .65).
pub(super) fn apply(s: &mut String) {
    for (key, new) in [
        (" if(s==44u){a.finish=", " if(s==50u||s==51u){return bodyPage(raw,tint,uv,lod,packed);}\n if(s==44u){a.finish="),
        ("select(select(.46,.35,legacy),select(.79,.65,legacy),charted);", "select(select(.46,.35,legacy),select(.79,.65,legacy),charted||style==50u);"),
        ("if(!subject || fur){result*=reflectedScale;}", "if(!subject || fur){result*=reflectedScale;}\n  if(style==50u && !charted){let bake=clamp(tint,vec3f(0.),vec3f(1.65));result+=a.ink*(1.-f.y*.75)*bake*bake*(.79+.21*bake)*select(.29*clamp(1.1-.435*room[1033].w,.6,1.08),.18,legacy)*contact;}"),
        ("select(1.,.848,style>=32u && style<=38u)", "select(1.,.848,(style>=32u && style<=38u)||style==51u)"),
    ] {
        assert_eq!(s.matches(key).count(), 1, "body page {key}");
        *s = s.replacen(key, new, 1);
    }
    s.push('\n');
    s.push_str(include_str!("../body_page.wgsl"));
}
