
// Bodies the eye stands in (src/inside.rs): the game draws them from their front side only, so what shows its back is left out.
// `n` is the point normal in the world; the face's own direction is turned to the eye first, so no winding is needed.
fn shows_back(v:Out)->bool{
 let g=cross(dpdx(v.world),dpdy(v.world));
 let to_eye=select(g,-g,dot(g,v.world)>0.);
 return dot(v.n,to_eye)<0.;
}
// What of a body is left out comes with its place in the list, in the top bits of the page number (src/inside.rs puts it there).
// 1: the faces are turned inside out, so their backs are what the game shows; 2: both sides stay; 4: what lies closer to the eye than half
// a metre goes; 8: closer than 3 m.
fn leaves(v:Out)->bool{
 let how=v.slot>>24u;let d=dot(v.world,v.world);
 let back=shows_back(v);
 if((how&4u)!=0u&&d<.25){return true;}
 if((how&8u)!=0u&&d<9.){return true;}
 return (how&2u)==0u&&back!=((how&1u)!=0u);
}
fn plain(v:Out)->Out{var o=v;o.slot=v.slot&0xffffffu;return o;}
@fragment fn inside_solid(v:Out)->Winner{
 let gone=leaves(v);
 let w=moving_solid(plain(v));
 if(gone){discard;}
 return w;
}
@fragment fn inside_cutout(v:Out)->Winner{
 let gone=leaves(v);
 let w=cutout(plain(v));
 if(gone){discard;}
 return w;
}
