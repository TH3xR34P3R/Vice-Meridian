// Adapted from Mandy 3926478e, crates/leonida-gpu/src/upscaler_clean.rs
//! Broken texels (a NaN, an infinity) taken out of the colour and the motion vectors the title hands its upscaler,
//! before ours gets them: `LARP_UPSCALER_CLEAN`, opt in with 1.
//!
//! An upscaler that takes one in spreads it over the block around it and keeps it in its history: black or grey squares
//! that stay for some frames.
//!
//! One pass of ours where the dispatch stands, in the title's list, over both textures together: one change of heap,
//! root signature and pipeline, and the title's state set again once. The title's textures are never written: each is
//! copied into a texture of ours of its size and format, which the upscaler is given in its place, and on the way
//! - a colour with a broken channel takes the mean of the sound ones around it ([`SHADER`]'s `around`; black, in the
//!   brightest place of the picture, would be a dot the upscaler keeps), a broken alpha is 0;
//! - a broken component of a motion vector is 0 (the vectors around it can be of another object).
//!
//! Every sound texel goes through to the bit, a negative one too: nothing says that the upscalers do without those.
//!
//! Only formats of floats are copied ([`float_format`]); no other can hold a NaN.
//!
//! One copy of each, for the lists of each of the two host queues, is enough however many frames are on their way: the
//! list that writes a copy is the one the upscaler reads it on, between this pass's own transitions, and a queue runs
//! its lists in order. The copies are written again each frame before they are read, so they have no residency priority
//! of their own (Windows's default, under the title's targets).
//!
//! Off, nothing is made and nothing recorded. A failure is said once and gives the pass up for the run: the upscaler
//! gets the title's textures.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::s;

use crate::host::{HostList, transition};
use crate::object::This;

const SWITCH: &str = "LARP_UPSCALER_CLEAN";

/// The pass. Constants: the texture's size, the part of it that is the picture, and which of the two it is. `t0` the
/// title's texture, `u0` ours, `u1` the counters in synchronized tests only.
const SHADER: &str = r"
cbuffer Constants : register(b0) {
    uint2 size;
    uint2 render;
    uint is_colour;
};
Texture2D<float4> given : register(t0);
RWTexture2D<float4> clean : register(u0);
#ifdef TEST_COUNTS
RWByteAddressBuffer broken : register(u1);
#endif

// (By the bits: the compiler takes a comparison of a number with itself for true.)
bool4 sound(float4 v) {
    return (asuint(v) & 0x7f800000u) != 0x7f800000u;
}

// What stands in for the broken colour at `at`: the mean of the sound ones around it, one texel away, else two, else
// four; 0 where all of them are broken. The brightest of three or more is left out, so that a lone spark beside it is
// not made wider; it never goes into the sum, where it would round the colours of a dark place away.
float3 around(int2 at) {
    float4 sum = 0.0;
    [loop] for (int reach = 1; reach <= 4 && sum.w == 0.0; reach *= 2) {
        float3 top = 0.0;
        [loop] for (uint i = 0; i < 9; i++) {
            int2 beside = at + reach * (int2(i % 3, i / 3) - 1);
            if (all(beside >= 0) && all(beside < int2(render))) {
                float3 v = given.Load(int3(beside, 0)).rgb;
                if (all(sound(float4(v, 0.0)))) {
                    v = max(v, 0.0);
                    bool brighter = dot(v, 1.0) > dot(top, 1.0);
                    sum += float4(brighter ? top : v, 1.0);
                    top = brighter ? v : top;
                }
            }
        }
        sum += sum.w > 2.0 ? float4(0.0, 0.0, 0.0, -1.0) : float4(top, 0.0);
    }
    return sum.rgb / max(sum.w, 1.0);
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= size)) {
        return;
    }
    float4 v = given.Load(int3(id.xy, 0));
    bool4 ok = sound(v);
    [branch] if (!all(ok)) {
        [branch] if (is_colour != 0 && !all(ok.rgb)) {
            v = float4(around(int2(id.xy)), ok.a ? v.a : 0.0);
        } else {
            v = float4(ok.r ? v.r : 0.0, ok.g ? v.g : 0.0, ok.b ? v.b : 0.0, ok.a ? v.a : 0.0);
        }
#ifdef TEST_COUNTS
        // (Past the picture is what the upscaler does not read.)
        if (all(id.xy < render)) {
            if (is_colour != 0) {
                broken.InterlockedAdd(0, 1u);
                if (id.y < render.y / 2) {
                    broken.InterlockedAdd(4, 1u);
                }
            } else {
                broken.InterlockedAdd(8, 1u);
            }
        }
#endif
    }
    clean[id.xy] = v;
}
";

/// The constants' 32-bit values.
const CONSTANTS: usize = 5;
/// The pass's group: 8 by 8 texels.
const GROUP: u32 = 8;
/// Views in our heap: a frame writes four (each texture's shader view and its copy's unordered access
/// view), which last until its list has run.
const VIEWS: u32 = 64;
const FRAME_VIEWS: u32 = 4;
/// The state a copy rests in: the one the upscalers are told their inputs are in.
const REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;

fn enabled(value: Option<&str>) -> bool {
    value == Some("1")
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| enabled(std::env::var(SWITCH).ok().as_deref()))
}

/// The pass was given up for the run.
static GIVEN_UP: AtomicBool = AtomicBool::new(false);

fn give_up(why: String) {
    if !GIVEN_UP.swap(true, Relaxed) {
        tracing::warn!("upscaler input cleaning: given up for the run; the upscaler gets the title's own textures: {why} ({SWITCH})");
    }
}

/// The format of floats a texture of `format` is read and copied in; none where it cannot hold a NaN.
fn float_format(format: DXGI_FORMAT) -> Option<DXGI_FORMAT> {
    Some(match format {
        DXGI_FORMAT_R11G11B10_FLOAT => DXGI_FORMAT_R11G11B10_FLOAT,
        DXGI_FORMAT_R16G16B16A16_TYPELESS | DXGI_FORMAT_R16G16B16A16_FLOAT => DXGI_FORMAT_R16G16B16A16_FLOAT,
        DXGI_FORMAT_R32G32B32A32_TYPELESS | DXGI_FORMAT_R32G32B32A32_FLOAT => DXGI_FORMAT_R32G32B32A32_FLOAT,
        DXGI_FORMAT_R16G16_TYPELESS | DXGI_FORMAT_R16G16_FLOAT => DXGI_FORMAT_R16G16_FLOAT,
        DXGI_FORMAT_R32G32_TYPELESS | DXGI_FORMAT_R32G32_FLOAT => DXGI_FORMAT_R32G32_FLOAT,
        _ => return None,
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Colour,
    Vectors,
}

/// What a copy is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Key {
    kind: Kind,
    /// The host queue the list runs on (`crate::queues`).
    queue: usize,
    format: DXGI_FORMAT,
    size: [u32; 2],
}

impl Key {
    /// Copies of one input on one queue, whatever their size and format: there is one at a time.
    fn same_place(self, other: Key) -> bool {
        (self.kind, self.queue) == (other.kind, other.queue)
    }

    /// SDKs can query the resource dimensions. A larger copy also exposes unwritten borders.
    fn serves(self, wanted: Key) -> bool {
        self == wanted
    }
}

static COPIES: Mutex<Vec<(Key, ID3D12Resource)>> = Mutex::new(Vec::new());

/// Lets the copies go once the card is done with them (the title's context for its upscaler goes: at its end, and before
/// every change of size or of upscaler).
pub(crate) fn release() {
    let old = std::mem::take(&mut *COPIES.lock().unwrap_or_else(|e| e.into_inner()));
    if !old.is_empty() {
        crate::host::retire(old);
    }
}

fn copy_for(device: &ID3D12Device, key: Key) -> Result<ID3D12Resource, String> {
    let mut copies = COPIES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, copy)) = copies.iter().find(|(have, _)| have.serves(key)) {
        return Ok(copy.clone());
    }
    if let Some(at) = copies.iter().position(|(have, _)| have.same_place(key)) {
        crate::host::retire(copies.swap_remove(at));
    }
    let [width, height] = key.size;
    if !usable(device, key.format) {
        return Err(format!("format {} cannot be read and stored by shaders on this card", key.format.0));
    }
    let made = texture(device, key).map_err(|e| format!("its copy ({:?}, {width}x{height}, format {}: {e})", key.kind, key.format.0))?;
    tracing::info!(
        of = ?key.kind,
        size = format_args!("{width}x{height}"),
        format = key.format.0,
        mib = format_args!("{:.1}", allocated(device, &made) as f64 / f64::from(1 << 20)),
        "upscaler input cleaning: active, a copy is made; broken texels (NaN, infinite) go no further than it ({SWITCH})"
    );
    copies.push((key, made.clone()));
    Ok(made)
}

/// What `texture` takes of the card.
fn allocated(device: &ID3D12Device, texture: &ID3D12Resource) -> u64 {
    // SAFETY: plain queries of a live resource.
    unsafe { device.GetResourceAllocationInfo(0, &[texture.GetDesc()]) }.SizeInBytes
}

fn texture(device: &ID3D12Device, key: Key) -> windows::core::Result<ID3D12Resource> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(key.size[0]),
        Height: key.size[1],
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: key.format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: plain creation of a texture.
    unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, REST, None, &mut made)? };
    let made = made.ok_or_else(windows::core::Error::empty)?;
    crate::hostmem::committed(crate::hostmem::Pool::Sharpen, &heap, &made);
    Ok(made)
}

/// Each bit reserves four descriptors until the list and its GPU work retire.
/// Fall back to the original textures if every descriptor is still in flight.
struct ViewLease {
    available: &'static AtomicU32,
    first: u32,
}

impl ViewLease {
    fn take(available: &'static AtomicU32) -> Option<Self> {
        let free = available.fetch_update(std::sync::atomic::Ordering::Acquire, Relaxed, |bits| {
            bits.checked_sub(1).map(|less| bits & less)
        }).ok()?;
        Some(Self { available, first: free.trailing_zeros() * FRAME_VIEWS })
    }
}

impl Drop for ViewLease {
    fn drop(&mut self) {
        self.available.fetch_or(1 << (self.first / FRAME_VIEWS), std::sync::atomic::Ordering::Release);
    }
}

/// The pipeline and descriptor pool can be shared across queues.
struct Pass {
    views: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
    available: AtomicU32,
    root: ID3D12RootSignature,
    pipeline: ID3D12PipelineState,
}

fn pass(device: &ID3D12Device) -> Option<&'static Pass> {
    static PASS: OnceLock<Option<Pass>> = OnceLock::new();
    PASS.get_or_init(|| Pass::new(device).map_err(|e| give_up(format!("its objects ({e})"))).ok()).as_ref()
}

/// The title makes its upscaler's context, some time before the first frame it gives it: the pass is made meanwhile, on
/// a thread of its own. A dispatch that comes first waits for it, or makes it.
pub(crate) fn prepare() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if !on() || STARTED.swap(true, Relaxed) {
        return;
    }
    // (With no thread to be had the first dispatch makes it.)
    let _ = std::thread::Builder::new().name("larp-upscaler-clean".into()).spawn(|| {
        if let Some(host) = crate::host::host() {
            let _ = pass(&host.device);
        }
    });
}

impl Pass {
    fn new(device: &ID3D12Device) -> windows::core::Result<Pass> {
        Self::build(device, SHADER, false)
    }

    fn build(device: &ID3D12Device, shader: &str, test_counts: bool) -> windows::core::Result<Pass> {
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        let range = |kind, at| D3D12_DESCRIPTOR_RANGE {
            RangeType: kind,
            NumDescriptors: 1,
            BaseShaderRegister: 0,
            RegisterSpace: 0,
            OffsetInDescriptorsFromTableStart: at,
        };
        // t0, then u0.
        let ranges = [range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 0), range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, 1)];
        let params = [
            crate::host::root_param_constants(0, CONSTANTS as u32),
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                        NumDescriptorRanges: ranges.len() as u32,
                        pDescriptorRanges: ranges.as_ptr(),
                    },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
            // u1: the counts, a root view.
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_UAV,
                Anonymous: D3D12_ROOT_PARAMETER_0 { Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: 1, RegisterSpace: 0 } },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
        ];
        let desc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: if test_counts { 3 } else { 2 },
            pParameters: params.as_ptr(),
            NumStaticSamplers: 0,
            pStaticSamplers: std::ptr::null(),
            Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
        };
        let code = crate::host::compile(shader, s!("main"), s!("cs_5_1"))?;
        // SAFETY: the description points at the live parameters and ranges; the blob's bytes are used before it is
        // dropped; plain creations and queries.
        unsafe {
            let mut blob: Option<windows::Win32::Graphics::Direct3D::ID3DBlob> = None;
            D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)?;
            let blob = blob.ok_or_else(windows::core::Error::empty)?;
            let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
            let root: ID3D12RootSignature = device.CreateRootSignature(0, bytes)?;
            let pipeline: ID3D12PipelineState = device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                ..Default::default()
            })?;
            let views: ID3D12DescriptorHeap = device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: kind,
                NumDescriptors: VIEWS,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })?;
            Ok(Pass {
                cpu: views.GetCPUDescriptorHandleForHeapStart().ptr,
                gpu: views.GetGPUDescriptorHandleForHeapStart().ptr,
                step: device.GetDescriptorHandleIncrementSize(kind),
                views,
                available: AtomicU32::new((1 << (VIEWS / FRAME_VIEWS)) - 1),
                root,
                pipeline,
            })
        }
    }

    /// The views of `job` in the heap's slot `slot` and the one behind it; the table over the two.
    fn write_views(&self, device: &ID3D12Device, job: &Job, slot: u32) -> D3D12_GPU_DESCRIPTOR_HANDLE {
        let cpu = |at: u32| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: self.cpu + (at * self.step) as usize };
        // SAFETY: slots of our heap; the live title's texture and our copy, both of a format of `job.key`'s family.
        unsafe {
            device.CreateShaderResourceView(&job.given, Some(&srv(job.key.format)), cpu(slot));
            crate::shows::wrote(cpu(slot), Some(&job.given), "as the input cleaning's view of what the upscaler is to get");
            let uav = uav(job.key.format);
            device.CreateUnorderedAccessView(&job.copy, None::<&ID3D12Resource>, Some(&uav), cpu(slot + 1));
            crate::shows::wrote(cpu(slot + 1), Some(&job.copy), "as the input cleaning's view of its copy");
        }
        D3D12_GPU_DESCRIPTOR_HANDLE { ptr: self.gpu + u64::from(slot * self.step) }
    }
}

/// One texture to clean.
struct Job {
    given: ID3D12Resource,
    copy: ID3D12Resource,
    /// The texture's own size, and the format of its views.
    key: Key,
}

impl Job {
    /// The copy for `given`; `Ok(None)` where it is given as it is, for it cannot hold a broken texel.
    fn of(device: &ID3D12Device, given: &ID3D12Resource, kind: Kind, queue: usize) -> Result<Option<Job>, String> {
        // SAFETY: a live resource.
        let desc = unsafe { given.GetDesc() };
        let Some(format) = float_format(desc.Format) else {
            static SAID: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];
            if !SAID[kind as usize].swap(true, Relaxed) {
                tracing::info!(of = ?kind, format = desc.Format.0, "upscaler input cleaning: given as it is, its format holds no NaN (said once)");
            }
            return Ok(None);
        };
        if desc.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D
            || desc.DepthOrArraySize != 1
            || desc.SampleDesc.Count != 1
            || desc.Flags.0 & D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE.0 != 0
        {
            return Err(format!("{kind:?} is no plain 2D texture shaders read ({desc:?})"));
        }
        let key = Key { kind, queue, format, size: [desc.Width as u32, desc.Height] };
        Ok(Some(Job { given: given.clone(), copy: copy_for(device, key)?, key }))
    }

    fn constants(&self, render: [u32; 2]) -> [u32; CONSTANTS] {
        let [width, height] = self.key.size;
        [width, height, render[0].min(width), render[1].min(height), u32::from(self.key.kind == Kind::Colour)]
    }

    fn groups(&self) -> [u32; 2] {
        self.key.size.map(|n| n.div_ceil(GROUP))
    }
}

/// What the upscaler is given in place of the title's colour and motion vectors, each resting in the non-pixel shader
/// resource state; none: the title's own.
#[derive(Default)]
pub(crate) struct Cleaned {
    pub(crate) colour: Option<ID3D12Resource>,
    pub(crate) vectors: Option<ID3D12Resource>,
}

/// The pass recorded into `list`, the host list of `title_list`, on the host textures of the title's `colour` and motion
/// `vectors`, both readable by compute shaders, for a picture of `render`. The list keeps the copies; the title's state is
/// set again by its next draw or dispatch.
pub(crate) fn record(
    list: &HostList,
    state: &mut crate::draw::State,
    title_list: This,
    colour: &ID3D12Resource,
    vectors: &ID3D12Resource,
    render: [u32; 2],
) -> Cleaned {
    if !on() || GIVEN_UP.load(Relaxed) || render.contains(&0) {
        return Cleaned::default();
    }
    let Some(host) = crate::host::host() else { return Cleaned::default() };
    let device = &host.device;
    let queue = crate::list::host_queue(title_list);
    let Some(pass) = pass(device) else { return Cleaned::default() };
    let jobs = Job::of(device, colour, Kind::Colour, queue)
        .and_then(|colour| Ok([colour, Job::of(device, vectors, Kind::Vectors, queue)?]));
    let jobs = match jobs {
        Ok(jobs) => jobs,
        Err(why) => {
            give_up(why);
            release();
            return Cleaned::default();
        }
    };
    if jobs.iter().all(Option::is_none) {
        return Cleaned::default();
    }
    let Some(lease) = ViewLease::take(&pass.available) else { return Cleaned::default() };
    let first = lease.first;
    list.hold(Box::new(lease));
    crate::cardzones::own(list, "layer: upscaler input cleaning");
    #[cfg(feature = "diagnostics")]
    list.note_op(|| "upscaler input cleaning (ours): the colour and the motion vectors copied without broken texels".to_owned());
    let unordered = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
    let moved = |from, to| jobs.iter().flatten().map(|job| transition(&job.copy, from, to)).collect::<Vec<_>>();
    let l = &list.list;
    // SAFETY: an open list; the title's textures, live and readable; our copies, which the list keeps; our heap, root
    // signature and pipeline live for the process. The dispatches write separate copies.
    unsafe {
        list.flush_pending_barriers();
        l.ResourceBarrier(&moved(REST, unordered));
        l.SetDescriptorHeaps(&[Some(pass.views.clone())]);
        l.SetComputeRootSignature(&pass.root);
        l.SetPipelineState(&pass.pipeline);
        for (i, job) in jobs.iter().enumerate() {
            let Some(job) = job else { continue };
            let constants = job.constants(render);
            let [x, y] = job.groups();
            l.SetComputeRoot32BitConstants(0, CONSTANTS as u32, constants.as_ptr().cast(), 0);
            l.SetComputeRootDescriptorTable(1, pass.write_views(device, job, first + 2 * i as u32));
            l.Dispatch(x, y, 1);
        }
        l.ResourceBarrier(&moved(unordered, REST));
    }
    state.after_foreign(list);
    let [colour, vectors] = jobs.map(|job| {
        job.map(|job| {
            list.keep(&job.copy);
            job.copy
        })
    });
    Cleaned { colour, vectors }
}

#[cfg(all(test, windows))]
mod tests;
#[cfg(all(test, windows))]
mod software;

// Adapted from Mandy 3926478e, crates/leonida-gpu/src/firefly.rs
fn usable(device: &ID3D12Device, format: DXGI_FORMAT) -> bool {
    let mut support = D3D12_FEATURE_DATA_FORMAT_SUPPORT { Format: format, ..Default::default() };
    // SAFETY: a plain query into a struct of its size.
    let asked = unsafe {
        device.CheckFeatureSupport(D3D12_FEATURE_FORMAT_SUPPORT, (&raw mut support).cast(), std::mem::size_of_val(&support) as u32)
    };
    asked.is_ok()
        && support.Support1.0 & D3D12_FORMAT_SUPPORT1_SHADER_LOAD.0 != 0
        && support.Support1.0 & D3D12_FORMAT_SUPPORT1_TYPED_UNORDERED_ACCESS_VIEW.0 != 0
        && support.Support2.0 & D3D12_FORMAT_SUPPORT2_UAV_TYPED_STORE.0 != 0
}

// Adapted from Mandy 3926478e, crates/leonida-gpu/src/rr/decode.rs
fn srv(format: DXGI_FORMAT) -> D3D12_SHADER_RESOURCE_VIEW_DESC {
    D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: format,
        ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
    }
}

// Adapted from Mandy 3926478e, crates/leonida-gpu/src/rr/decode.rs
fn uav(format: DXGI_FORMAT) -> D3D12_UNORDERED_ACCESS_VIEW_DESC {
    D3D12_UNORDERED_ACCESS_VIEW_DESC {
        Format: format,
        ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
        Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_UAV { MipSlice: 0, PlaneSlice: 0 } },
    }
}
