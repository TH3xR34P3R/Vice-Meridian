// Private endpoint adapter for the title's Windows spatial output.
// No global audio changes. Only known mono float object streams participate.
#define NOMINMAX
#include <windows.h>
#include <mmdeviceapi.h>
#include <SpatialAudioClient.h>
#include <cmath>
#include <algorithm>
#include <new>
#include <atomic>
#include <cstring>

namespace {
std::atomic<unsigned> blocks{0};
constexpr float ceiling = 0.891250938f; // -1 dBFS, before spatial rendering
struct Mix {
    struct Lane { float *samples; const void* owner; };
    Lane lanes[128]{};
    unsigned used=0, frames=0;
    float target, gain, release;
    bool bypass=false;
    Mix(float factor, unsigned hz):target(factor),gain(factor),
        release(1.f-std::exp(-1.f/(0.18f*hz))) {}
    void begin(unsigned n) { used=0; frames=n; bypass=false; }
    void add(float* p, unsigned n, const void* owner=nullptr) {
        if(!owner)owner=p;
        if (!frames || !p || n!=frames || used==128) { bypass=true; return; }
        for(unsigned i=0;i<used;i++) {
            if(lanes[i].owner==owner){lanes[i].samples=p;return;}
            if(lanes[i].samples==p){bypass=true;return;}
        }
        lanes[used++]={p,owner};
    }
    // Common envelope across objects preserves relative placement. Attack
    // within this quantum, recover smoothly over subsequent samples.
    void finish() {
        if (!used || bypass || !frames) { begin(0); return; }
        float peak=0.f;
        for(unsigned i=0;i<used;i++) for(unsigned j=0;j<frames;j++) {
            auto &s=lanes[i].samples[j];
            if(!std::isfinite(s)) s=0;
            peak=std::max(peak,std::fabs(s));
        }
        const float cap=peak>0 ? std::min(target,ceiling/peak) : target;
        gain=std::min(gain,cap);
        for(unsigned j=0;j<frames;j++){
            gain=std::min(cap,gain+(target-gain)*release);
            for(unsigned i=0;i<used;i++) lanes[i].samples[j]*=gain;
        }
        blocks.fetch_add(1,std::memory_order_relaxed);
        begin(0);
    }
};

template<class T,class D,class Base=T> struct Adapter : T {
    std::atomic<ULONG> refs{1};
    T* real;
    explicit Adapter(T* p):real(p){}
    ~Adapter(){real->Release();}
    ULONG STDMETHODCALLTYPE AddRef() override { return ++refs; }
    ULONG STDMETHODCALLTYPE Release() override {
        auto n=--refs; if(!n) delete static_cast<D*>(this); return n;
    }
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID id,void** out) override {
        if(!out) return E_POINTER;
        if(id==__uuidof(IUnknown)||id==__uuidof(T)||id==__uuidof(Base)){
            *out=static_cast<T*>(this);AddRef();return S_OK;
        }
        *out=nullptr; return E_NOINTERFACE;
    }
};
using Render=ISpatialAudioObjectRenderStream;
struct Stream final : Adapter<Render,Stream,ISpatialAudioObjectRenderStreamBase> {
    Mix mix;
    SRWLOCK guard=SRWLOCK_INIT;
    Stream(Render*p,float factor,unsigned hz):Adapter(p),mix(factor,hz){}
    HRESULT STDMETHODCALLTYPE GetAvailableDynamicObjectCount(UINT32*n) override {return real->GetAvailableDynamicObjectCount(n);}
    HRESULT STDMETHODCALLTYPE GetService(REFIID id,void**p) override {return real->GetService(id,p);}
    HRESULT STDMETHODCALLTYPE Start() override {return real->Start();}
    HRESULT STDMETHODCALLTYPE Stop() override {return real->Stop();}
    HRESULT STDMETHODCALLTYPE Reset() override {
        AcquireSRWLockExclusive(&guard);mix.begin(0);
        auto hr=real->Reset();ReleaseSRWLockExclusive(&guard);return hr;
    }
    HRESULT STDMETHODCALLTYPE BeginUpdatingAudioObjects(UINT32*d,UINT32*f) override {
        auto hr=real->BeginUpdatingAudioObjects(d,f);
        AcquireSRWLockExclusive(&guard);mix.begin(SUCCEEDED(hr)&&f?*f:0);
        ReleaseSRWLockExclusive(&guard);return hr;
    }
    HRESULT STDMETHODCALLTYPE EndUpdatingAudioObjects() override {
        AcquireSRWLockExclusive(&guard);mix.finish();ReleaseSRWLockExclusive(&guard);
        return real->EndUpdatingAudioObjects();
    }
    HRESULT STDMETHODCALLTYPE ActivateSpatialAudioObject(AudioObjectType,ISpatialAudioObject**) override;
};
struct Object final : Adapter<ISpatialAudioObject,Object,ISpatialAudioObjectBase> {
    Stream* stream;
    Object(ISpatialAudioObject*p,Stream*s):Adapter(p),stream(s){s->AddRef();}
    ~Object(){
        AcquireSRWLockExclusive(&stream->guard);
        auto &m=stream->mix;
        for(unsigned i=0;i<m.used;i++) if(m.lanes[i].owner==this) {
            m.lanes[i]=m.lanes[--m.used]; break;
        }
        ReleaseSRWLockExclusive(&stream->guard);
        stream->Release();
    }
    HRESULT STDMETHODCALLTYPE GetBuffer(BYTE**p,UINT32*n) override {
        auto hr=real->GetBuffer(p,n);
        if(SUCCEEDED(hr)&&p&&n){
            AcquireSRWLockExclusive(&stream->guard);
            auto last=reinterpret_cast<float*>(*p);
            stream->mix.add(last,*n/sizeof(float),this);
            ReleaseSRWLockExclusive(&stream->guard);
        }
        return hr;
    }
    HRESULT STDMETHODCALLTYPE SetEndOfStream(UINT32 n) override {return real->SetEndOfStream(n);}
    HRESULT STDMETHODCALLTYPE IsActive(BOOL*b) override {return real->IsActive(b);}
    HRESULT STDMETHODCALLTYPE GetAudioObjectType(AudioObjectType*t) override {return real->GetAudioObjectType(t);}
    HRESULT STDMETHODCALLTYPE SetPosition(float x,float y,float z) override {return real->SetPosition(x,y,z);}
    HRESULT STDMETHODCALLTYPE SetVolume(float v) override {return real->SetVolume(v);}
};
HRESULT Stream::ActivateSpatialAudioObject(AudioObjectType t,ISpatialAudioObject**p){
    auto hr=real->ActivateSpatialAudioObject(t,p);
    if(SUCCEEDED(hr)&&p&&*p) if(auto o=new(std::nothrow) Object(*p,this)) *p=o;
    return hr;
}
struct Client final : Adapter<ISpatialAudioClient,Client> {
    float factor;
    Client(ISpatialAudioClient*p,float f):Adapter(p),factor(f){}
    HRESULT STDMETHODCALLTYPE GetStaticObjectPosition(AudioObjectType t,float*x,float*y,float*z) override {return real->GetStaticObjectPosition(t,x,y,z);}
    HRESULT STDMETHODCALLTYPE GetNativeStaticObjectTypeMask(AudioObjectType*t) override {return real->GetNativeStaticObjectTypeMask(t);}
    HRESULT STDMETHODCALLTYPE GetMaxDynamicObjectCount(UINT32*n) override {return real->GetMaxDynamicObjectCount(n);}
    HRESULT STDMETHODCALLTYPE GetSupportedAudioObjectFormatEnumerator(IAudioFormatEnumerator**p) override {return real->GetSupportedAudioObjectFormatEnumerator(p);}
    HRESULT STDMETHODCALLTYPE GetMaxFrameCount(const WAVEFORMATEX*f,UINT32*n) override {return real->GetMaxFrameCount(f,n);}
    HRESULT STDMETHODCALLTYPE IsAudioObjectFormatSupported(const WAVEFORMATEX*f) override {return real->IsAudioObjectFormatSupported(f);}
    HRESULT STDMETHODCALLTYPE IsSpatialAudioStreamAvailable(REFIID id,const PROPVARIANT*p) override {return real->IsSpatialAudioStreamAvailable(id,p);}
    HRESULT STDMETHODCALLTYPE ActivateSpatialAudioStream(const PROPVARIANT*p,REFIID id,void**out) override {
        auto hr=real->ActivateSpatialAudioStream(p,id,out);
        if(FAILED(hr)||!out||!*out||id!=__uuidof(Render)||!p||p->vt!=VT_BLOB||
           !p->blob.pBlobData||p->blob.cbSize<sizeof(SpatialAudioObjectRenderStreamActivationParams))return hr;
        SpatialAudioObjectRenderStreamActivationParams params{};
        std::memcpy(&params,p->blob.pBlobData,sizeof(params));
        const auto f=params.ObjectFormat;
        if(!f||f->nChannels!=1||f->wBitsPerSample!=32||f->nBlockAlign!=4||!f->nSamplesPerSec)return hr;
        const GUID ieee={3,0,0x10,{0x80,0,0,0xaa,0,0x38,0x9b,0x71}};
        if(f->wFormatTag!=3 && !(f->wFormatTag==0xfffe && f->cbSize>=22 &&
           reinterpret_cast<const WAVEFORMATEXTENSIBLE*>(f)->SubFormat==ieee))return hr;
        if(auto s=new(std::nothrow) Stream(static_cast<Render*>(*out),factor,f->nSamplesPerSec))*out=static_cast<Render*>(s);
        return hr;
    }
};
struct Device final : Adapter<IMMDevice,Device> {
    float factor;
    Device(IMMDevice*p,float f):Adapter(p),factor(f){p->AddRef();}
    HRESULT STDMETHODCALLTYPE Activate(REFIID id,DWORD ctx,PROPVARIANT*p,void**out) override {
        auto hr=real->Activate(id,ctx,p,out);
        if(SUCCEEDED(hr)&&id==__uuidof(ISpatialAudioClient)&&out&&*out)
            if(auto c=new(std::nothrow) Client(static_cast<ISpatialAudioClient*>(*out),factor))*out=static_cast<ISpatialAudioClient*>(c);
        return hr;
    }
    HRESULT STDMETHODCALLTYPE OpenPropertyStore(DWORD mode,IPropertyStore**out) override {return real->OpenPropertyStore(mode,out);}
    HRESULT STDMETHODCALLTYPE GetId(LPWSTR*p) override {return real->GetId(p);}
    HRESULT STDMETHODCALLTYPE GetState(DWORD*p) override {return real->GetState(p);}
};
}
extern "C" IMMDevice* vm_gain_device(IMMDevice*p,float factor){
    return p?new(std::nothrow) Device(p,factor):nullptr;
}
extern "C" void vm_gain_drop(IMMDevice*p){p->Release();}
extern "C" unsigned vm_gain_blocks(){return blocks.load(std::memory_order_relaxed);}
