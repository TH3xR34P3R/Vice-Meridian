// Vice Meridian player-screen background. SDR. Preserve the 3440 x 1440 source aspect.
// Only draw for the player prompt or a pillarboxed loading movie.
#include "ReShade.fxh"
texture VMTitleTex < source = "VM-Title.png"; > {
    Width = 3440; Height = 1440; Format = RGBA8;
};
sampler VMTitle { Texture = VMTitleTex; };
float3 readVM(float2 p) {
    return tex2Dlod(ReShade::BackBuffer, float4((p + 0.5) * BUFFER_PIXEL_SIZE,0,0)).rgb;
}
float3 vmPrompt(float2 offset, float scale) {
    return readVM(float2(BUFFER_WIDTH, BUFFER_HEIGHT) - offset * scale);
}
bool vmButtons(float scale) {
    return vmPrompt(float2(84,58),scale).r >= 0.8 &&
           vmPrompt(float2(60,58),scale).r >= 0.8 &&
           vmPrompt(float2(259,58),scale).r >= 0.8 &&
           vmPrompt(float2(235,58),scale).r >= 0.8 &&
           vmPrompt(float2(247,54),scale).r <= 0.08;
}
bool vmMatches() {
    float2 size = float2(BUFFER_WIDTH,BUFFER_HEIGHT);
    float3 bg = readVM(size * 0.5);
    bool matched = all(abs(bg - float3(32,32,44)/255.0) <= 0.018);
    if (matched) matched = vmButtons(size.y / 1440.0) || vmButtons(1.0) ||
        vmButtons(size.x / 3440.0) || vmButtons(min(size.x / 2560.0,size.y / 1440.0));
    if (matched) {
    for (int j=0; j<4; ++j) {
        for (int i=0; i<6; ++i) {
            float2 probe = float2(152+620*i,96+405*j) / float2(3440,1440);
            if (any(abs(readVM(probe * size) - bg) > 0.006)) matched = false;
        }
    }
    }
    return matched;
}
// Reference positions are relative to the centred 16:9 movie, in height units.
float3 vmProbe(float x, float y) {
    return readVM(float2(BUFFER_WIDTH*0.5,0) + float2(x-516.0,y)*(BUFFER_HEIGHT/432.0));
}
// Identify the movie by its charcoal graphic bands and empty margins, not
// colours in the illustration. Two clear bands on one side suffice when
// foreground objects overlap the other side.
bool vmBand(float3 rgb) {
    return all(abs(rgb-float3(32,32,44)/255.0)<0.012);
}
bool vmLoading() {
    bool active=false;
    if (BUFFER_WIDTH*9 > BUFFER_HEIGHT*16+18) {
        float pad=floor((BUFFER_WIDTH*9.0-BUFFER_HEIGHT*16.0)/18.0);
        float lx=floor(pad*0.5);
        float rx=BUFFER_WIDTH-1.0-lx;
        bool bands=(vmBand(vmProbe(340,10)) && vmBand(vmProbe(340,420))) ||
                   (vmBand(vmProbe(820,10)) && vmBand(vmProbe(820,420)));
        if (bands) {
            // F9 covers one corner but leaves both outside edges clear.
            bool leftClear=true;
            bool rightClear=true;
            bool rails=true;
            // Require a panel at the HUD inset, not an illustration that
            // extends part-way into a margin during a transition.
            float inset=min(lx,floor(BUFFER_HEIGHT*13.0/720.0));
            bool leftPanel=false;
            bool rightPanel=false;
            for (int k=0;k<3;++k) {
                float y=floor(BUFFER_HEIGHT*(0.2+0.3*k));
                if (any(readVM(float2(lx,y))>0.012)) leftClear=false;
                if (any(readVM(float2(rx,y))>0.012)) rightClear=false;
                if (any(readVM(float2(inset,y))>0.055)) leftPanel=true;
                if (any(readVM(float2(BUFFER_WIDTH-1.0-inset,y))>0.055)) rightPanel=true;
                if (any(readVM(float2(0,y))>0.012) ||
                    any(readVM(float2(BUFFER_WIDTH-1,y))>0.012)) rails=false;
            }
            active=rails && ((leftClear && rightClear) ||
                  (leftPanel && rightClear) || (rightPanel && leftClear));
        }
    }
    return active;
}
void VMTitleVS(in uint id : SV_VertexID, out float4 pos : SV_Position, out float2 uv : TEXCOORD0, out float scene : TEXCOORD1) {
    PostProcessVS(id,pos,uv);
    scene=0.0;
    if (!vmMatches()) {
        if (vmLoading()) scene=1.0;
        else pos=float4(-2,-2,0,1);
    }
}
float4 VMTitlePS(float4 p : SV_Position, float2 uv : TEXCOORD0, float scene : TEXCOORD1) : SV_Target {
    if (scene>0.5) {
        // Map directly into the current frame. Integrate a linear ramp in
        // sampling rate so position and slope stay continuous at both ends.
        float halfOut=(BUFFER_WIDTH-1.0)*0.5;
        float pad=floor((BUFFER_WIDTH*9.0-BUFFER_HEIGHT*16.0)/18.0);
        float halfIn=halfOut-pad;
        float offset=p.x-0.5*BUFFER_WIDTH;
        float inner=halfIn*0.35;
        float d=abs(offset)-inner;
        if (d<=0.0) discard;
        // Preserve the overlay in the side bar. If it crosses the movie
        // boundary, don't stretch its text into the rest of this row.
        float edgeX=offset<0.0 ? pad-1.0 : BUFFER_WIDTH-pad;
        if (any(readVM(float2(edgeX,floor(p.y)))>0.012)) discard;
        if (abs(offset)>halfIn && any(readVM(floor(p.xy))>0.012)) discard;
        float ramp=halfIn*0.32;
        float integrated=d<ramp ? d*d/(2.0*ramp) : d-0.5*ramp;
        float src=abs(offset)-pad*integrated/(halfOut-inner-0.5*ramp);
        float sx=0.5+sign(offset)*min(src,halfIn)/BUFFER_WIDTH;
        return tex2Dlod(ReShade::BackBuffer,float4(sx,uv.y,0,0));
    }
    // Contain the complete logo and horizon. Only sample narrow edge bands
    // beyond the source to avoid a second logo or a repeated skyline.
    float ratio = (BUFFER_WIDTH * 1440.0) / (BUFFER_HEIGHT * 3440.0);
    float2 src = (uv - 0.5) * max(float2(ratio,1.0/ratio),float2(1,1)) + 0.5;
    float2 excess = src - saturate(src);
    float d = length(excess);
    float2 edge = saturate(src) - excess / (1.0 + 16.0*d);
    float4 art = tex2Dlod(VMTitle,float4(edge,0,0));
    if (d > 0.0) {
        float2 tangent = abs(excess.x)>0.0 ? float2(0,1) : float2(1,0);
        float2 radius = tangent * min(0.045,0.55*d);
        float3 blur = art.rgb * 4.0;
        for (int n=1; n<=3; ++n) {
            float2 stepUV = radius * (float(n)/3.0);
            blur += (4.0-n)*(tex2Dlod(VMTitle,float4(saturate(edge+stepUV),0,0)).rgb +
                            tex2Dlod(VMTitle,float4(saturate(edge-stepUV),0,0)).rgb);
        }
        art.rgb = lerp(blur/16.0,float3(0.035,0.02,0.1),0.82*smoothstep(0.0,0.32,d));
    }
    float4 game = tex2D(ReShade::BackBuffer,uv);
    float3 delta = abs(game.rgb - float3(32,32,44)/255.0);
    float keep = smoothstep(0.018,0.065,max(delta.r,max(delta.g,delta.b)));
    art.rgb *= 1.0 - 0.46*smoothstep(0.76,0.99,uv.y)*smoothstep(0.72,0.93,uv.x);
    return float4(lerp(art.rgb,game.rgb,keep),game.a);
}
technique VMPlayerScreen < ui_label = "Vice Meridian - Player screen"; enabled = true; > {
    pass {
        VertexShader = VMTitleVS;
        PixelShader = VMTitlePS;
    }
}
