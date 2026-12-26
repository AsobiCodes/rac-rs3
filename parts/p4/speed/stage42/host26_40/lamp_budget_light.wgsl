  if(rating>bar && faint<1.){let part=rating*known*(1.-faint);asked+=part;seen+=part*open;}
  let light=power*e.rgb*(known*attenuation+(1.-known)*faint);let blind=power*e.rgb*((1.-known)*(1.-faint));
