//! The moving pictures, as small GPU programs. All colours come from the current look, and all of them listen to your music.
pub const NAMES: [&str; 4] = ["Bay", "Tide", "Beacon", "Lanterns"];
pub fn code(scene: &str) -> String { format!("{HEAD}{}{FOOT}", match scene { "Tide" => TIDE, "Beacon" => BEACON, "Lanterns" => LANTERNS, _ => BAY }) }

/// A harbour at night in three dimensions: moving water that mirrors everything above it, a lighthouse, a town that is your spectrum.
const BAY: &str = r#"
float ns(float2 p){ float2 i=floor(p), f=frac(p); f=f*f*(3-2*f); return lerp(lerp(h2(i),h2(i+float2(1,0)),f.x),lerp(h2(i+float2(0,1)),h2(i+1),f.x),f.y); }
float fbm(float2 p){ float s=0,a=.5; [unroll] for(int i=0;i<4;i++){ s+=a*ns(p); p=mul(p,float2x2(1.6,1.2,-1.2,1.6)); a*=.5; } return s; }
float ridge(float x,float k){ return k==0 ? .030+.055*fbm(float2(x*1.1+3,1))+.05*exp(-pow((x-.95)*1.6,2)) : .012+.05*fbm(float2(x*2.1+9,7))+.052*smoothstep(.16,.46,x)*smoothstep(1.24,.64,x)+.05*smoothstep(-.55,-1.1,x); }
static const float2 LAMP=float2(.40,.205);     // clear of the widgets down the right
// Everything above the waterline, by direction. The water looks here too, so reflections come for free.
float3 world(float2 p,float blur){
  float3 warm=fire(), pale=lerp(ink.rgb,dusk.rgb,.22); float day=light>.5; float3 night=day?deep():deep()*.72; float y=max(p.y,0);
  float3 low=lerp(deep(),dusk.rgb,day>.5?.95:.62), mid_=lerp(deep(),accent.rgb,day>.5?.05:.20); float3 c=lerp(lerp(low,mid_,1-exp(-y*7.5)),night,1-exp(-y*2.3)); c+=dusk.rgb*exp(-y*16)*.10*(1-day)+warm*exp(-y*30)*exp(-pow(p.x-.30,2)*3)*.16*(1-day);
  float cl=fbm(float2(p.x*1.3+flow*.018,y*5.2+.2)); c=lerp(c,lerp(low,day>.5?float3(1,1,1):dusk.rgb,.35+.35*day),smoothstep(.46,.86,cl)*exp(-y*2.4)*.55);
  float2 g=p*230; float2 id=floor(g); float st=step(.9925,h2(id)); float2 o=frac(g)-.5; c+=ink.rgb*st*exp(-dot(o,o)*22)*(.35+.65*sin(time*(1+2*h2(id+3))+h2(id+7)*40)*.5+.3)*smoothstep(.05,.5,y)*(1-day)*(1-blur);
  // moon
  float2 m=p-float2(-.50,.44); float r=length(m); c+=lerp(pale,accent.rgb,.45)*(.24*exp(-r*5.5)+.08*exp(-r*1.7))*(1+.5*bass)*(1-.6*day); c=lerp(c,lerp(day>.5?float3(1,1,1):ink.rgb,dusk.rgb,.12)*(1-.13*smoothstep(.42,.7,fbm(m*17+4))),smoothstep(.048,.0455-blur*.02,r)*(1-.4*day));
  // far hills, then the town in front of them, one light for each note
  c=lerp(c,lerp(low,night,.55),smoothstep(-.003,.003,ridge(p.x,0)-p.y));
  // the beam sweeps round in depth: long when it points sideways, a flare when it points at you
  float a=flow*.55, cs=cos(a), sn=sin(a); float2 q=p-LAMP; [unroll] for(int s=-1;s<=1;s+=2){ float d=s*cs, al=q.x*sign(d), len=.08+1.5*abs(d); float w=.006+.085*max(al,0); float near=s*sn;
    c+=warm*step(0,al)*exp(-pow(abs(q.y+al*.04)/w,2)*1.6)*exp(-al/len*1.5)*smoothstep(0,.02,al)*(.30+.35*bass)*(.5+.5*near)*(1-.5*day)*(1+.8*fbm(float2(p.x*6-flow*.3,p.y*9))); c+=warm*pow(saturate(near),26)*(.75*exp(-length(q)*8)+.12*exp(-length(q)*2.6))*(1-.6*day); }
  float h=ridge(p.x,1); float3 land=lerp(night*.42,low,.05+.25*day); float on=smoothstep(-.0022,.0022,h-p.y); c=lerp(c,land,on);
  [unroll] for(int k=0;k<2;k++){ float n=k?66:44; float cx=(p.x+1.4)*n, ci=floor(cx); float lx=(ci+.34+.32*h1(ci+k*31))/n-1.4, ly=.006+.8*h1(ci*3.1+k*5)*max(ridge(lx,1)-.012,.004); if(h1(ci*7.3+k)>.36){ float b=band(frac(h1(ci*1.9+k)*3.7)*.9); float2 e=(p-float2(lx,ly))*float2(1,.9); float dd=length(e), ed=smoothstep(0,.22,frac(cx))*smoothstep(1,.78,frac(cx)); float3 lc=lerp(warm,lerp(accent.rgb,ink.rgb,.35),step(.74,h1(ci*5.7))); c+=lc*(smoothstep(.0030+.002*b,.0008,dd)*(.55+.9*b)+exp(-dd*dd*(15000-6000*b))*(.22+.75*b)*ed)*(1-.5*day); } }
  // lighthouse
  float2 t=p-float2(LAMP.x,.112); float tw=.0135-.045*t.y; float tower=smoothstep(.0015,-.0015,max(abs(t.x)-tw,max(-t.y-.05,t.y-.082))); float stripe=step(.5,frac(t.y*24)); c=lerp(c,lerp(lerp(night,ink.rgb,.30),lerp(night,accent.rgb,.5),stripe)*(.8+.4*smoothstep(tw,-tw,t.x)),tower);
  c=lerp(c,night*.5,smoothstep(.0015,-.0015,max(abs(q.x)-.0145,abs(q.y+.0125)-.002))); c=lerp(c,night*.5,smoothstep(.0015,-.0015,max(abs(q.x)+q.y*1.1-.0225,.0105-q.y))); c=lerp(c,lerp(warm,ink.rgb,.6),smoothstep(.0015,-.0015,max(abs(q.x)-.0085,abs(q.y)-.0105))); c+=warm*exp(-length(q)*30)*(.7+bass)*(1-.6*day);
  // a small boat with a lantern
  float bx=-.10+.16*sin(time*.021); float2 b=p-float2(bx,.004+.0014*sin(time*.9)); float ro=.05*sin(time*.7); b=float2(b.x*cos(ro)-b.y*sin(ro),b.x*sin(ro)+b.y*cos(ro)); float hull=max(abs(b.x)-.034-b.y*.6,abs(b.y-.0075)-.0065); float sail=max(max(-(b.x+.003),b.x*1.0+b.y*.36-.034),.016-b.y); float jib=max(max(b.x+.006,-b.x*1.0+b.y*.40-.033),.018-b.y);
  c=lerp(c,lerp(night*.45,warm,.05),smoothstep(.0013,-.0013,hull)); c=lerp(c,lerp(lerp(low,ink.rgb,.45),warm,.18)*(.7+4*b.y),smoothstep(.0013,-.0013,min(sail,jib))*.94); float ln=length(b-float2(-.031,.017)); c+=warm*(smoothstep(.0034,.001,ln)+exp(-ln*75)*(.45+.9*mid));
  return c; }
float wave(float2 p){ float t=time*.55, s=0; s+=sin(p.x*.55+p.y*.8+t*1.1)*.30; s+=sin(-p.x*.9+p.y*1.25-t*1.4)*.17; s+=(fbm(p*.9+float2(t*.45,-t*.62))-.5)*.75; s+=(fbm(p*2.7+float2(-t*.8,t*.7))-.5)*.26; return s; }
float3 scene(float2 uv,float asp){
  float2 p=float2((uv.x-.5)*asp,.60-uv.y); p+=float2(p0*.022,-p1*.012); float3 low=lerp(deep(),dusk.rgb,light>.5?.95:.62), c;
  float swellY=.0012*sin(time*.5); p.y+=swellY;
  if(p.y>0) c=world(p*1.02,0);
  else {
    float3 ro=float2(0,1.9).xyx; ro.z=0; float3 rd=normalize(float3(p.x,p.y,1.0)); float t=ro.y/max(-rd.y,.0008); float2 w=ro.xz+rd.xz*t; w.y+=time*.16; float far_=1/(1+t*.055); float e=.02+.012*t;
    float hh=wave(w); float2 n=float2(wave(w+float2(e,0))-hh,wave(w+float2(0,e))-hh)/e; n*=(.13+.10*bass)*far_;
    [loop] for(int i=0;i<4;i++){ float g=time-beats[i]; if(g<4){ float2 d=w-float2(-.3,5.2+time*.16); float l=length(d); n+=d/max(l,.01)*sin((l-g*2.6)*5)*exp(-abs(l-g*2.6)*1.7)*exp(-g*.9)*.13; } }
    float3 N=normalize(float3(-n.x,1,-n.y)), R=reflect(rd,N); float2 q=float2(R.x,abs(R.y))/max(R.z,.12); q.x+=p0*0; float fr=.05+.95*pow(1-saturate(dot(-rd,N)),4.2); fr=max(fr,.34);
    float3 sky=world(q,.6)*.5+world(q*float2(1,1.35)+float2(.004,.006),1)*.5; float3 body=light>.5?lerp(deep()*.80,deep()*.95,saturate(hh)):lerp(deep()*.30,lerp(deep(),accent.rgb,.10)*.62,.25+.35*saturate(hh)); c=lerp(body,sky,fr); float2 mo=(q-float2(-.50,.44))*float2(5.5,1.5); c+=lerp(accent.rgb,ink.rgb,.6)*exp(-dot(mo,mo)*1.5)*(.16+.35*smoothstep(.10,.55,hh))*(1-light*.7);
    c+=glow()*pow(saturate(hh*1.5+.1),3)*.05*(1+3*treble)*far_; c=lerp(c,low,exp(-abs(p.y)*75)*.38);
  }
  float mist=fbm(float2(p.x*1.7-flow*.05,p.y*9+flow*.02)); c=lerp(c,lerp(low,dusk.rgb,.18),exp(-abs(p.y)*17)*mist*(.42+.35*level));
  float2 v=uv-.5; c*=1-.42*dot(v,v)*(1-light*.7); return c; }
"#;

pub const HEAD: &str = r#"
cbuffer C:register(b0){ float2 res; float time; float flow; float level,bass,mid,treble; float4 beats; float4 glass,ink,accent,high,dusk,lamp; float light,p0,p1,p2; float4 bd[16]; };
#define PI 3.14159265
float bi(int i){ i=clamp(i,0,63); return bd[i/4][i%4]; }
float band(float x){ x=saturate(x)*63; int i=(int)x; return lerp(bi(i),bi(i+1),smoothstep(0,1,x-i)); }
float swell(float x){ float s=0,w=0; [loop] for(int i=-6;i<=6;i++){ float k=exp(-i*i*.075); float y=saturate(x+i*.0135)*63; int n=(int)y; s+=lerp(bi(n),bi(n+1),y-n)*k; w+=k; } return saturate(s/w*1.75); }
float h1(float n){ return frac(sin(n*127.1)*43758.5453); }
float h2(float2 p){ float3 q=frac(float3(p.xyx)*.1031); q+=dot(q,q.yzx+33.33); return frac((q.x+q.y)*q.z); }
float3 deep(){ return high.rgb; }
float3 fire(){ return light>.5?lamp.rgb:lerp(lamp.rgb,ink.rgb,.10); }
float3 glow(){ return light>.5?lerp(lerp(accent.rgb,dusk.rgb,.55),float3(1,1,1),.15):lerp(accent.rgb,ink.rgb,.12); }
"#;

pub const TIDE: &str = r#"
float3 scene(float2 uv,float asp){
  float3 far=lerp(deep(),dusk.rgb,light>.5?.95:.72), c=lerp(deep()*(light>.5?1:.7),far,pow(saturate(uv.y/.52),2.1));
  float2 q=float2((uv.x-.5)*asp,uv.y-.43); float r=length(q), R=.105+.022*bass;
  c=lerp(c,lerp(fire(),dusk.rgb,saturate((r-R)*5)),(.40+.3*bass)*exp(-max(r-R,0)*6.0));
  c=lerp(c,lerp(lerp(dusk.rgb,fire(),.45),lerp(fire(),light>.5?fire():ink.rgb,.42),saturate(-q.y/R*.6+.55)),smoothstep(.0016,-.0016,r-R));
  [loop] for(int i=0;i<9;i++){
    float t=i/8.0, x=(uv.x-.5)*asp, dir=(i%2)*2-1;
    float s=sin(x*(5.2-t*2.6)+flow*(.5+t*.5)*dir+i*2.1)*.5+sin(x*(9.1-t*4)-flow*.7+i*4.7)*.28+sin(x*17+flow*.9*dir+i)*.1;
    float b=swell(sqrt((uv.x-.5)*(uv.x-.5)+.0016)*1.45+t*.12+.03*sin(x*3+i*1.7));
    float y=.505+t*t*.4+t*.06-(s*(.008+.026*t)+b*(.035+.12*t)), d=uv.y-y;
    float3 water=lerp(lerp(lerp(deep(),dusk.rgb,.42),accent.rgb,.10),deep()*(light>.5?.9:.75),pow(t,.62));
    float path=exp(-abs(x)*(5.5-3*t))*(.5+.5*sin(uv.y*res.y*.11+flow*3+i*2+x*26));
    water=lerp(water,fire(),path*.42*(1-t*.75)*(.55+bass));
    c=lerp(c,water,smoothstep(-.0009,.0009,d));
    c=lerp(c,glow(),smoothstep(-.0009,.0009,d)*exp(-d*(110-55*t))*(.13+.62*b));
    c=lerp(c,glow(),exp(-abs(d)*res.y*.75)*(.22+.7*b)*(1-.35*t));
  }
  return c; }
"#;

pub const BEACON: &str = r#"
float3 scene(float2 uv,float asp){
  float2 q=float2((uv.x-.5)*asp,uv.y-.47); float r=length(q), a=atan2(q.x,-q.y), R=.158+.014*bass;
  float3 c=lerp(lerp(deep(),dusk.rgb,light>.5?.8:.46),deep()*(light>.5?1:.62),smoothstep(.05,1.0,r));
  float w=a-flow*.32, beam=pow(abs(cos(w)),26)+.45*pow(abs(cos(w+PI*.5)),60);
  c=lerp(c,lerp(fire(),dusk.rgb,saturate(r*1.5)),beam*smoothstep(R,R+.05,r)*exp(-r*1.7)*(.2+.42*level+.25*bass));
  [loop] for(int i=0;i<4;i++){ float g=time-beats[i]; if(g<3.2){ float rr=R+.05+g*.36; c=lerp(c,glow(),exp(-abs(r-rr)*(170-40*g))*.55*exp(-g*1.35)); } }
  float n=144, k=(a/(2*PI)+.5)*n, id=floor(k), m=abs(id+.5-n*.5)/(n*.5), b=band(1-m);
  float ang=((id+.5)/n-.5)*2*PI, along=dot(q,float2(sin(ang),-cos(ang))), side=abs(dot(q,float2(cos(ang),sin(ang))));
  float len=.006+.21*b, half_=R*PI/n*.52, d=length(float2(side,max(max(R+.018-along,along-(R+.018+len)),0)))-half_;
  float3 bar=lerp(lerp(accent.rgb,dusk.rgb,.35),light>.5?accent.rgb*.55:fire(),saturate((along-R)/.15));
  c=lerp(c,glow(),exp(-max(d,0)*95)*.28*b); c=lerp(c,bar,smoothstep(.0012,-.0006,d)*(.42+.58*saturate(b*1.6)));
  c=lerp(c,glow(),exp(-abs(r-R)*res.y*.55)*.85);
  float orb=.034+.024*bass; c=lerp(c,fire(),exp(-max(r-orb,0)*22)*(.3+.6*bass)*step(r,R)); c=lerp(c,light>.5?accent.rgb:lerp(ink.rgb,fire(),smoothstep(0,orb,r)*.6),smoothstep(.0014,-.0014,r-orb)*.97);
  return c; }
"#;

pub const LANTERNS: &str = r#"
float3 lamps(float3 c,float2 p,float asp,float dim){
  [loop] for(int i=0;i<34;i++){
    float z=h1(i+1.3), s=lerp(.010,.034,z*z), sp=.012+.02*z, life=frac(h1(i*3.7)+flow*sp), b=bi((int)(h1(i*7.9)*56));
    float2 o=float2((h1(i*5.1)-.5)*asp*1.06+sin(flow*.3+i)*.02*(1+z), .70-life*.78);
    float fade=smoothstep(0,.12,life)*smoothstep(1,.86,life)*dim; float2 d=p-o;
    d.x*=1.22+.18*clamp(d.y/s,-1.4,1.4); float r=length(d*float2(1,.86));
    float3 warm=lerp(lamp.rgb,lerp(accent.rgb,dusk.rgb,.4),.75*h1(i*2.3));
    c=lerp(c,warm,exp(-max(r-s,0)*(34-14*b))*(.07+.5*b)*fade);
    float body=smoothstep(.0016,-.0016,r-s); c=lerp(c,lerp(warm*(light>.5?1:.72),light>.5?warm:lerp(warm,ink.rgb,.38),saturate(.25+.85*b+d.y/s*.3)),body*fade*(.5+.5*z));
  } return c; }
float3 scene(float2 uv,float asp){
  float2 p=float2((uv.x-.5)*asp,uv.y); float H=.735; float3 far=lerp(deep(),dusk.rgb,light>.5?.95:.58);
  float3 sky=lerp(deep(),far,pow(saturate(uv.y/H),2.4)), c;
  if(uv.y<H){
    c=sky; float2 g=floor(uv*res/3); float st=step(.9988,h2(g))*(1-uv.y/H); c=lerp(c,ink.rgb,st*(.35+.35*sin(time*1.4+h2(g+7)*40))*(light>.5?0:1));
    c=lamps(c,p,asp,1); float hill=H-.028-.022*sin(p.x*2.3+1)-.013*sin(p.x*5.9)-.05*bass*exp(-p.x*p.x*2)*0; c=lerp(c,lerp(deep()*(light>.5?.9:.55),far,.18),smoothstep(-.0009,.0009,uv.y-hill));
  } else {
    float k=(uv.y-H)/(1-H), wob=(.0025+.011*k)*(1+2.2*bass); float2 m=float2(p.x+sin(uv.y*(210-120*k)+flow*2.6)*wob+sin(uv.y*71-flow*1.7+p.x*5)*wob*.7,H-(uv.y-H)*1.5);
    c=lerp(far,deep(),pow(k,.6)); c=lamps(c,m,asp,.62*(1-.45*k));
    float rip=pow(.5+.5*sin(uv.y*res.y*.16/(.35+k)+flow*2+sin(p.x*7+flow)*2),9); c=lerp(c,fire(),rip*(.03+.2*band(abs(p.x)*.9))*(1-k*.6));
  }
  c=lerp(c,glow(),exp(-abs(uv.y-H)*res.y*.5)*(.18+.4*level)); return c; }
"#;

pub const FOOT: &str = r#"
float4 main(float4 pos:SV_Position):SV_Target{
  float2 uv=pos.xy/res; float3 c=scene(uv,res.x/res.y);
  c+=(h2(pos.xy+frac(time)*61)-.5)/255*1.6;    // hides colour steps in the gradients
  return float4(saturate(c),1); }
"#;
