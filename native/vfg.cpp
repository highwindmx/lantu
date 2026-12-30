// Native fixed-function VFG graph. Implements the subset of VSScript 4 that
// mpv uses for frame delivery. No Python interpreter and no script execution.
#define NOMINMAX
#include <windows.h>
#include <cstdio>
#include <cmath>
#include <atomic>
#include <string>
#include <stdexcept>
#include <memory>
#include <array>
#include <cstdint>
#include <filesystem>
#include <algorithm>
#include <mutex>
#define getVSScriptAPI unusedVSScriptAPI
#include "VSScript4.h"
#undef getVSScriptAPI
#include "kernel.inc"

namespace fs=std::filesystem;
using Ptr=void*;
static fs::path home(){
    wchar_t name[32768];
    auto n=GetModuleFileNameW(nullptr,name,32768);
    return fs::path(std::wstring(name,n)).parent_path();
}
static HMODULE load(const fs::path &path) {
    HMODULE mod=LoadLibraryExW(path.c_str(),nullptr,LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32);
    if(!mod)throw std::runtime_error("Missing "+path.filename().string()+" ("+std::to_string(GetLastError())+")");
    return mod;
}
template<class T> static T func(HMODULE lib,const char *name) {
    auto proc=GetProcAddress(lib,name);
    if(!proc)throw std::runtime_error(std::string("Unavailable API: ")+name);
    return reinterpret_cast<T>(proc);
}
static void check(int code,const char* label) {
    if(code)throw std::runtime_error(std::string(label)+" ("+std::to_string(code)+")");
}
#define CHECK(call) check((call),#call)
#define BIND(dll,fn,...) int (*fn)(__VA_ARGS__)=func<decltype(fn)>(dll,#fn)
struct Runtime {
    fs::path dir=home()/L"Components"/L"VFG-1.3.1";
    HMODULE driver=load([](){wchar_t sys[MAX_PATH];GetSystemDirectoryW(sys,MAX_PATH);return fs::path(sys)/"nvcuda.dll";}());
    HMODULE cu=load(dir/"cudart64_12.dll"),im=load(dir/"NVCVImage.dll"),fx=load(dir/"NVVideoEffects.dll");
    HMODULE model=load(dir/"nvVFXVideoFrameGeneration.dll");
    BIND(cu,cudaSetDevice,int);
    BIND(cu,cudaDeviceGetAttribute,int*,int,int);
    BIND(cu,cudaMalloc,Ptr*,size_t);
    BIND(cu,cudaFree,Ptr);
    BIND(cu,cudaMallocHost,Ptr*,size_t);
    BIND(cu,cudaFreeHost,Ptr);
    BIND(cu,cudaMemcpyAsync,Ptr,const void*,size_t,int,Ptr);
    BIND(cu,cudaStreamCreate,Ptr*);
    BIND(cu,cudaStreamDestroy,Ptr);
    BIND(cu,cudaStreamSynchronize,Ptr);
    BIND(cu,cudaMemcpy2DAsync,Ptr,size_t,const void*,size_t,size_t,size_t,int,Ptr);
    BIND(driver,cuModuleLoadData,Ptr*,const void*);
    BIND(driver,cuModuleGetFunction,Ptr*,Ptr,const char*);
    BIND(driver,cuModuleUnload,Ptr);
    BIND(driver,cuLaunchKernel,Ptr,unsigned,unsigned,unsigned,unsigned,unsigned,unsigned,unsigned,Ptr,Ptr*,Ptr*);
    BIND(im,NvCVImage_Init,Ptr,unsigned,unsigned,int,Ptr,int,int,unsigned,unsigned);
    BIND(fx,NvVFX_CreateEffect,const char*,Ptr*);
    BIND(fx,NvVFX_SetCudaStream,Ptr,const char*,Ptr);
    BIND(fx,NvVFX_SetImage,Ptr,const char*,Ptr);
    BIND(fx,NvVFX_SetU32,Ptr,const char*,unsigned);
    BIND(fx,NvVFX_Load,Ptr);
    BIND(fx,NvVFX_Run,Ptr,int);
    void (*destroy)(Ptr)=func<decltype(destroy)>(fx,"NvVFX_DestroyEffect");
};
static Runtime& runtime(){static Runtime rt;return rt;}

static const VSAPI *vs=nullptr;
// The VFG bridge already has a CPU copy of each source frame. Sample a
// low-resolution color field here rather than reading back a UHD swap chain.
static std::atomic<bool> requested{false};
static std::mutex gridLock;
using Grid=std::array<uint8_t,160*90*4>;
static Grid grid;
static bool fresh=false;
VS_EXTERNAL_API(int) glassVfgBackdrop(uint8_t *dst,size_t len) noexcept {
    std::lock_guard guard(gridLock);
    requested.store(dst!=nullptr);
    if(!dst){fresh=false;return 0;}
    if(!fresh || len!=grid.size())return 0;
    std::copy(grid.begin(),grid.end(),dst);
    fresh=false;
    return 1;
}
static void sample(const VSFrame *frame,const VSVideoInfo& vi){
    if(!requested.exchange(false))return;
    Grid pixels{};
    const auto &f=vi.format;
    const uint8_t *plane[3];
    ptrdiff_t stride[3];
    for(int c=0;c<3;c++){
        plane[c]=vs->getReadPtr(frame,c);
        stride[c]=vs->getStride(frame,c);
    }
    auto props=vs->getFramePropertiesRO(frame);
    int err=0;
    bool wide=vs->mapGetInt(props,"_ColorSpace",0,&err)==9;
    bool limited=vs->mapGetInt(props,"_ColorRange",0,&err)!=0||err;
    auto byte=[](float v){return uint8_t(std::clamp(v,0.f,255.f));};
    for(int j=0;j<90;j++)for(int i=0;i<160;i++){
        int x=(2*i+1)*vi.width/320,y=(2*j+1)*vi.height/180;
        auto read=[&](int c){
            auto row=plane[c]+stride[c]*(y>>(c?f.subSamplingH:0));
            int col=x>>(c?f.subSamplingW:0);
            return f.bitsPerSample==10?reinterpret_cast<const uint16_t*>(row)[col]*.25f:float(row[col]);
        };
        float l=read(0),u=read(1)-128,v=read(2)-128;
        if(limited){l=(l-16)*1.16438f;u*=1.1384f;v*=1.1384f;}
        auto p=pixels.data()+4*(160*j+i);
        p[0]=byte(l+v*(wide?1.4746f:1.5748f));
        p[1]=byte(l-u*(wide?.16455f:.18732f)-v*(wide?.57135f:.46812f));
        p[2]=byte(l+u*(wide?1.8814f:1.8556f));
    }
    std::lock_guard guard(gridLock);
    grid=pixels;
    fresh=true;
}
struct Params{Ptr plane,rgb;int w,h,sx,sy,ten,limited;float kr,kb;};
static_assert(sizeof(Params)==48);
struct Effect{
    Runtime &r=runtime();
    Ptr cuda=nullptr,mod=nullptr,kernel=nullptr,fx=nullptr;
    Params p{};
    Ptr rgb[3]={};
    Ptr staging[2]={};
    int boundMultiplier=0;
    std::mutex slots[2];
    size_t bytes=0;
    // NvCVImage_Init attaches to caller-owned CUDA memory. The SDK fills
    // opaque descriptors whose addresses remain stable until effect teardown.
    alignas(16) unsigned char descriptors[3][256]={};
    int multiplier=2;
    bool matches(const VSVideoInfo &vi,int m)const{
        const auto &f=vi.format;
        return m==multiplier && vi.width==p.w && vi.height==p.h &&
               f.colorFamily==cfYUV && f.sampleType==stInteger &&
               f.bitsPerSample==(p.ten?10:8) && f.subSamplingW==p.sx && f.subSamplingH==p.sy;
    }
    void init(const VSVideoInfo& vi,int m){
        multiplier=m;
        auto &f=vi.format;
        if(f.colorFamily!=cfYUV || f.sampleType!=stInteger ||
           (f.bitsPerSample!=8 && f.bitsPerSample!=10) || f.subSamplingW>2 || f.subSamplingH>2 ||
           vi.width<=0 || vi.height<=0 || vi.width>8192 || vi.height>8192)
            throw std::runtime_error("VFG requires 8/10-bit YUV input");
        p.w=vi.width;p.h=vi.height;p.sx=f.subSamplingW;p.sy=f.subSamplingH;p.ten=f.bitsPerSample==10;
        CHECK(r.cudaSetDevice(0));
        CHECK(r.cudaStreamCreate(&cuda));
        CHECK(r.cuModuleLoadData(&mod,ptx));
        CHECK(r.cuModuleGetFunction(&kernel,mod,"convert"));
        CHECK(r.NvVFX_CreateEffect("VideoFrameGeneration",&fx));
        CHECK(r.NvVFX_SetCudaStream(fx,"CudaStream",cuda));
        size_t pixels=size_t(p.w)*p.h;
        bytes=(pixels+2*(pixels>>(p.sx+p.sy)))*(1+p.ten);
        CHECK(r.cudaMalloc(&p.plane,bytes));
        // Two bounded, page-locked buffers let the next pair stage its input
        // while CUDA works on the current pair. Fall back to per-plane copies.
        if(std::max(p.w,p.h)>=3840 && bytes<=32*1024*1024){
            for(auto& buffer:staging){
                Ptr ptr=nullptr;
                if(!r.cudaMallocHost(&ptr,bytes))buffer=ptr;
            }
        }
        const char* names[]={"SrcImage0","SrcImage1","DstImage0"};
        for(int i=0;i<3;++i){
            CHECK(r.cudaMalloc(&rgb[i],pixels*4));
            // NVCV_RGB10A2/P32 or NVCV_RGBA/U8, interleaved, CUDA device.
            CHECK(r.NvCVImage_Init(descriptors[i],p.w,p.h,p.w*4,rgb[i],p.ten?13:6,p.ten?11:1,0,1));
            CHECK(r.NvVFX_SetImage(fx,names[i],descriptors[i]));
        }
        CHECK(r.NvVFX_SetU32(fx,"InputWidth",p.w));
        CHECK(r.NvVFX_SetU32(fx,"InputHeight",p.h));
        CHECK(r.NvVFX_SetU32(fx,"Mode",1));
        CHECK(r.NvVFX_SetU32(fx,"FrameMultiplier",multiplier));
        boundMultiplier=multiplier;
        CHECK(r.NvVFX_Load(fx));
    }
    ~Effect(){
        if(!cuda)return;
        r.cudaSetDevice(0);
        r.cudaStreamSynchronize(cuda);
        if(fx)r.destroy(fx);
        for(auto ptr:rgb)if(ptr)r.cudaFree(ptr);
        for(auto ptr:staging)if(ptr)r.cudaFreeHost(ptr);
        if(p.plane)r.cudaFree(p.plane);
        if(mod)r.cuModuleUnload(mod);
        r.cudaStreamDestroy(cuda);
    }
    void transfer(const VSFrame* input,VSFrame* output){
        auto dev=static_cast<unsigned char*>(p.plane);
        for(int i=0;i<3;i++){
            size_t width=(p.w>>(i?p.sx:0))*(1+p.ten), height=p.h>>(i?p.sy:0);
            if(input)
                CHECK(r.cudaMemcpy2DAsync(dev,width,vs->getReadPtr(input,i),vs->getStride(input,i),width,height,1,cuda));
            else
                CHECK(r.cudaMemcpy2DAsync(vs->getWritePtr(output,i),vs->getStride(output,i),dev,width,width,height,2,cuda));
            dev+=width*height;
        }
    }
    void stage(const VSFrame* input,VSFrame* output,Ptr pinned){
        auto host=static_cast<unsigned char*>(pinned);
        for(int i=0;i<3;i++){
            size_t width=(p.w>>(i?p.sx:0))*(1+p.ten), height=p.h>>(i?p.sy:0);
            size_t stride=vs->getStride(input?input:output,i);
            auto src=input?vs->getReadPtr(input,i):host;
            auto dst=input?host:vs->getWritePtr(output,i);
            if(stride==width)memcpy(dst,src,width*height);
            else for(size_t y=0;y<height;y++)memcpy(dst+y*(input?width:stride),src+y*(input?stride:width),width);
            host+=width*height;
        }
    }
    void launch(int i){
        p.rgb=rgb[i];
        int inverse=i==2;
        Ptr args[]={&p,&inverse};
        CHECK(r.cuLaunchKernel(kernel,(p.w+15)/16,(p.h+15)/16,1,16,16,1,0,cuda,args,nullptr));
    }
    void interpolate(const VSFrame *a,const VSFrame *b,VSFrame *out,int step,int count,int distance,Ptr pinned){
        CHECK(r.cudaSetDevice(0));
        auto props=vs->getFramePropertiesRO(a);
        int err=0;
        auto cs=vs->mapGetInt(props,"_ColorSpace",0,&err);
        p.limited=vs->mapGetInt(props,"_ColorRange",0,&err)!=0||err;
        p.kr=0.2126f;p.kb=0.0722f;
        if(cs==9){p.kr=.2627f;p.kb=.0593f;}
        if(cs==5||cs==6){p.kr=.299f;p.kb=.114f;}
        // Only the CUDA work is serialized. Never assume that asynchronous
        // requests reached the effect in presentation order.
        if(distance!=0){
            if(distance==1)CHECK(r.cudaMemcpy2DAsync(rgb[0],p.w*4,rgb[1],p.w*4,p.w*4,p.h,3,cuda));
            else {transfer(a,nullptr);launch(0);}
            if(pinned)CHECK(r.cudaMemcpyAsync(p.plane,pinned,bytes,1,cuda));
            else transfer(b,nullptr);
            launch(1);
        }
        if(count!=boundMultiplier){
            CHECK(r.NvVFX_SetU32(fx,"FrameMultiplier",count));
            boundMultiplier=count;
        }
        CHECK(r.NvVFX_SetU32(fx,"FrameIndex",step));
        CHECK(r.NvVFX_Run(fx,1));
        launch(2);
        if(pinned)CHECK(r.cudaMemcpyAsync(pinned,p.plane,bytes,2,cuda));
        else transfer(nullptr,out);
        CHECK(r.cudaStreamSynchronize(cuda));
    }
};
static void report(const char* message)noexcept{
    wchar_t dir[32768];
    auto n=GetEnvironmentVariableW(L"GLASSPLAYER_TEST",dir,32768);
    if(n && n<32768){
        try{
            FILE *f=nullptr;
            if(!_wfopen_s(&f,(fs::path(dir)/"native-vfg.log").c_str(),L"a")){
                fprintf(f,"%s\n",message);fclose(f);
            }
        }catch(...){}
    }
}
// mpv tears down the entire VS graph on every seek. Retain just one
// compatible CUDA effect, never the old frame graph or any mpv frame.
static std::atomic<Effect*> idle{nullptr};
VS_EXTERNAL_API(void) glassVfgRelease() noexcept {delete idle.exchange(nullptr);}
static std::atomic<int> active{0};
static std::atomic<bool> seeking{false};
VS_EXTERNAL_API(void) glassVfgSeeking(int flag) noexcept {seeking.store(flag!=0);}
VS_EXTERNAL_API(int) glassVfgActive() noexcept {return active.load();}
// Extra frames per 1000 source intervals. A change applies only to new
// pairs, never to frames already promised to the host.
static std::atomic<int> budget{7000};
VS_EXTERNAL_API(void) glassVfgBudget(int extra) noexcept {
    budget.store(std::clamp(extra,0,7000));
}
struct Plan { int index,step,count; };
struct VSScript {
    VSCore *core=nullptr;
    VSNode *src=nullptr,*out=nullptr;
    VSVideoInfo info{};
    std::unique_ptr<Effect> effect;
    std::string error;
    bool reported=false;
    std::atomic<bool> failed{false};
    std::mutex gpu;
    std::mutex lock;
    // mpv asks for a contiguous window of at most eight frames, but the
    // callbacks within it can run out of order. Plan in presentation order.
    std::array<Plan,32> plans{};
    int next=0, source=0, fraction=0;
    bool plan(int n,Plan& result){
        std::lock_guard guard(lock);
        if(n<0 || n<next-int(plans.size()) || n>=next+8)return false;
        while(next<=n){
            int count=1;
            if(!seeking.load()){
                fraction+=std::min(budget.load(),(multiplier-1)*1000);
                count+=fraction/1000;
                fraction%=1000;
            }
            for(int step=0;step<count;++step){
                plans[next%plans.size()]={source,step,count};
                ++next;
            }
            ++source;
        }
        result=plans[n%plans.size()];
        return true;
    }
    int lastPair=-2;
    int multiplier=2;
    // user-data carries numeric settings only. Nonpositive targets mean
    // refresh rate (0) or half refresh when >=100 Hz (-1).
    void configure(const VSMap* vars){
        int err=0,limit=-1,height=2160,target=2,hz=60;
        auto opts=vs->mapGetData(vars,"user_data",0,&err);
        if(!err&&opts)sscanf_s(opts,"%d_%d_%d_%d",&limit,&height,&target,&hz);
        double fps=vs->mapGetFloat(vars,"container_fps",0,&err);
        auto refresh=vs->mapGetFloat(vars,"display_fps",0,&err);
        if(!(refresh>1))refresh=hz>1?hz:60;
        auto vi=vs->getVideoInfo(src);
        int low=std::min(vi->width,vi->height),high=std::max(vi->width,vi->height);
        if(height>0 && (low>height || high>(height==2160?4096:height*16/9)))multiplier=-2;
        else if((limit!=0||target<=0)&&!(fps>0))multiplier=-3;
        else if(limit!=0 && fps>(limit<0?refresh/2:limit)+0.06)multiplier=-1;
        else if(target>0) multiplier=std::clamp(target,2,8);
        else{
            auto cap=(target==-1 && refresh>=99.9)?refresh/2:refresh;
            multiplier=int(std::min(8.,std::floor((cap+0.15)/fps)));
            if(multiplier<2)multiplier=-4;
        }
    }
};
struct Frame {
    const VSFrame* ptr;
    ~Frame(){if(ptr)vs->freeFrame(ptr);}
};
static const VSFrame* VS_CC getFrame(int n,int reason,void* data,void**,VSFrameContext* ctx,VSCore* core,const VSAPI*) {
    auto *s=static_cast<VSScript*>(data);
    if(reason!=arInitial && reason!=arAllFramesReady)return nullptr;
    Plan plan{};
    if(!s->plan(n,plan)){
        vs->setFilterError("VFG request outside the playback queue",ctx);
        return nullptr;
    }
    auto [index,step,count]=plan;
    if(reason==arInitial){
        vs->requestFrameFilter(index,s->src,ctx);
        if(step)vs->requestFrameFilter(index+1,s->src,ctx);
        return nullptr;
    }
    Frame a{vs->getFrameFilter(index,s->src,ctx)},b{step?vs->getFrameFilter(index+1,s->src,ctx):nullptr};
    if(!a.ptr || (step && !b.ptr))return nullptr;
    auto& vi=s->info;
    if(count==1){
        sample(a.ptr,vi);
        return vs->addFrameRef(a.ptr);
    }
    VSFrame *out=b.ptr ? vs->newVideoFrame(&vi.format,vi.width,vi.height,a.ptr,core):vs->copyFrame(a.ptr,core);
    try{
        if(!out)throw std::runtime_error("No memory for VFG frame");
        if(b.ptr){
            auto& effect=*s->effect;
            std::unique_lock slot(effect.slots[index%2]);
            auto buf=effect.staging[index%2];
            if(buf)effect.stage(b.ptr,nullptr,buf);
            std::unique_lock gpu(s->gpu);
            if(s->failed)throw std::runtime_error("VFG stopped");
            try {
                effect.interpolate(a.ptr,b.ptr,out,step,count,index-s->lastPair,buf);
            }catch(...){
                s->failed=true;
                effect.r.cudaStreamSynchronize(effect.cuda);
                throw;
            }
            s->lastPair=index;
            if(!s->reported){
                report(vi.format.bitsPerSample==10?"NvVFX_Run OK RGB10A2":"NvVFX_Run OK RGBA8");
                s->reported=true;active.store(s->multiplier);
            }
            gpu.unlock();
            if(buf)effect.stage(nullptr,out,buf);
        }else sample(a.ptr,vi);
        auto props=vs->getFramePropertiesRW(out);
        int err=0;
        auto den=vs->mapGetInt(props,"_DurationDen",0,&err);
        if(!err&&den>0)vs->mapSetInt(props,"_DurationDen",den*count,maReplace);
        return out;
    }catch(const std::exception& e){
        s->failed=true;
        if(out)vs->freeFrame(out);
        report(e.what());vs->setFilterError(e.what(),ctx);return nullptr;
    }
}
static VSSCRIPTAPI make_api() {
    VSSCRIPTAPI api{};
    api.getAPIVersion=[]()noexcept{return VS_MAKE_VERSION(4,1);};
    api.getVSAPI=[](int)noexcept{return vs;};
    api.createScript=[](VSCore* core)noexcept->VSScript*{
        auto s=new(std::nothrow) VSScript();
        if(!s)return nullptr;
        s->core=core?core:vs->createCore(ccfDisableAutoLoading);
        if(!s->core){delete s;return nullptr;}
        vs->setThreadCount(5,s->core);
        return s;
    };
    api.getCore=[](VSScript* s)noexcept{return s->core;};
    api.setVariables=[](VSScript* s,const VSMap *vars)noexcept{
        int err=0;s->src=vs->mapGetNode(vars,"video_in",0,&err);
        if(!err && s->src)s->configure(vars);
        return err;
    };
    api.evaluateFile=[](VSScript *s,const char*)noexcept{
        try{
            if(!s->src)throw std::runtime_error("Missing mpv video input");
            s->info=*vs->getVideoInfo(s->src);
            active.store(0);
            s->effect.reset(idle.exchange(nullptr));
            if(s->multiplier<2){
                s->effect.reset();
                s->out=vs->addNodeRef(s->src);
                active.store(s->multiplier);
                report("VFG bypass");
                return 0;
            }
            s->info.numFrames*=s->multiplier;
            if(s->effect && s->effect->matches(s->info,s->multiplier)){
                report("VFG cache hit");
            }else{
                s->effect.reset();
                s->effect=std::make_unique<Effect>();
                s->effect->init(s->info,s->multiplier);
                report("VFG initialized");
            }
            VSFilterDependency dep{s->src,rpGeneral};
            s->out=vs->createVideoFilter2("GlassVFG",&s->info,getFrame,nullptr,fmParallel,&dep,1,s,s->core);
            if(!s->out)throw std::runtime_error("Cannot initialize frame graph");
            return 0;
        }catch(const std::exception& e){s->error=e.what();report(e.what());return 1;}
    };
    api.getError=[](VSScript* s)noexcept->const char*{return s->error.empty()?nullptr:s->error.c_str();};
    api.getOutputNode=[](VSScript* s,int idx)noexcept->VSNode*{return idx==0&&s->out?vs->addNodeRef(s->out):nullptr;};
    api.freeScript=[](VSScript *s)noexcept{
        if(s->out)vs->freeNode(s->out);
        if(s->src)vs->freeNode(s->src);
        vs->freeCore(s->core);
        active.store(0);
        if(s->effect && !s->failed)delete idle.exchange(s->effect.release());
        delete s;
    };
    return api;
}
VS_EXTERNAL_API(const VSSCRIPTAPI*) getVSScriptAPI(int version) noexcept {
    try{
        if((version>>16)!=4)return nullptr;
        static auto api=[](){
            auto core=load(home()/L"libvapoursynth.dll");
            auto get=func<const VSAPI*(*)(int)>(core,"getVapourSynthAPI");
            vs=get(VAPOURSYNTH_API_VERSION);
            if(!vs)throw std::runtime_error("VapourSynth API 4 not available");
            return make_api();
        }();
        return &api;
    }catch(const std::exception& e){report(e.what());return nullptr;}
}

