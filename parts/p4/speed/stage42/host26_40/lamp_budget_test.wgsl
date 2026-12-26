// known = the part of this lamp its own ray tells, the other part takes the share of the tested lamps. faint = too weak for a shadow.
  var known=1.;var faint=1.;var open=1.;let near=rating>.025 && distance(pos,eye())<88.;
  if(ordered && near){faint=1.-smoothstep(.025,.065,rating);if(bar>0.){known=smoothstep(bar,bar*1.25,rating);}}
  if(rays<most && near && rating>bar){
