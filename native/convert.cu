// Packed RGBA8 or RGB10A2 for NvVFX. Keep PQ/HLG code values in their
// native transfer function and preserve the original chroma subsampling.
struct Params {
    unsigned char *plane;
    unsigned *rgb;
    int w, h, sx, sy, ten, limited;
    float kr, kb;
};
__device__ inline int q(float x, int peak) {
    return min(peak, max(0, __float2int_rn(x)));
}
template<typename T>
__device__ void process(Params p, bool inverse) {
    int x = blockIdx.x * blockDim.x + threadIdx.x;
    int y = blockIdx.y * blockDim.y + threadIdx.y;
    if(x>=p.w || y>=p.h)return;
    int cw=p.w>>p.sx, ch=p.h>>p.sy;
    T *l=(T*)p.plane, *u=l+p.w*p.h, *v=u+cw*ch;
    int peak=p.ten?1023:255, shift=p.ten?10:8;
    float scale=p.ten?4.f:1.f;
    float y0=p.limited?16.f*scale:0.f, mid=128.f*scale;
    float ys=p.limited?219.f*scale:peak, cs=p.limited?224.f*scale:peak;
    float kr=p.kr, kb=p.kb, kg=1-kr-kb;
    int idx=y*p.w+x;
    if(!inverse) {
        int uv=(y>>p.sy)*cw+(x>>p.sx);
        float Y=(l[idx]-y0)/ys, cb=(u[uv]-mid)/cs, cr=(v[uv]-mid)/cs;
        float R=Y+2*(1-kr)*cr, B=Y+2*(1-kb)*cb, G=(Y-kr*R-kb*B)/kg;
        p.rgb[idx]=q(R*peak,peak)|(q(G*peak,peak)<<shift)|(q(B*peak,peak)<<(2*shift))|(p.ten?0xc0000000u:0xff000000u);
    } else if(x<cw && y<ch) {
        float cb=0.f,cr=0.f;
        for(int j=0;j<(1<<p.sy);++j)for(int i=0;i<(1<<p.sx);++i){
            int n=((y<<p.sy)+j)*p.w+(x<<p.sx)+i;
            unsigned c=p.rgb[n];
            float r=float(c&peak)/peak,g=float((c>>shift)&peak)/peak,b=float((c>>(2*shift))&peak)/peak;
            float Y=kr*r+kg*g+kb*b;
            l[n]=q(y0+ys*Y,peak);
            cb+=(b-Y)/(2*(1-kb));cr+=(r-Y)/(2*(1-kr));
        }
        float f=cs/(1<<(p.sx+p.sy));
        u[y*cw+x]=q(mid+cb*f,peak); v[y*cw+x]=q(mid+cr*f,peak);
    }
}
extern "C" __global__ void convert(Params p,int inverse) {
    if(p.ten)process<unsigned short>(p,inverse);
    else process<unsigned char>(p,inverse);
}

