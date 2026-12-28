// Adapted from Mandy 3926478e, crates/leonida-gpu/src/rr/software.rs
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;
use super::REST as READ;

pub(crate) fn half(bits: u16) -> f32 {
    let (sign, exp, frac) = (f32::from(bits >> 15) * -2.0 + 1.0, i32::from((bits >> 10) & 0x1F), f32::from(bits & 0x3FF));
    match exp {
        0 => sign * frac * 2f32.powi(-24),
        31 if frac == 0.0 => sign * f32::INFINITY,
        31 => f32::NAN,
        _ => sign * (1.0 + frac / 1024.0) * 2f32.powi(exp - 15),
    }
}

/// `v` as half precision bits, for the values that are exact there.
pub(crate) fn to_half(v: f32) -> u16 {
    if v.is_nan() {
        return 0x7E00;
    }
    if v == 0.0 {
        return 0;
    }
    let sign: u16 = if v < 0.0 { 0x8000 } else { 0 };
    let m = v.abs();
    let exp = m.log2().floor() as i32;
    assert!((-14..=15).contains(&exp), "{v}");
    let bits = sign | (((exp + 15) as u16) << 10) | (((m / 2f32.powi(exp) - 1.0) * 1024.0).round() as u16);
    assert_eq!(half(bits), v, "{v} is not exact in half precision");
    bits
}

/// The software adapter, with a list of ours to record into, held by one test at a time ([`warp`]).
pub(crate) struct Gpu {
    pub(crate) device: ID3D12Device,
    queue: ID3D12CommandQueue,
    pub(crate) list: ID3D12GraphicsCommandList,
    /// Kept alive with the list that records into it, and the upload buffers until the run.
    _allocator: ID3D12CommandAllocator,
    keep: Vec<ID3D12Resource>,
    /// (Last: let go once the rest is.)
    _one: std::sync::MutexGuard<'static, ()>,
}

/// The software adapter where there is one, for the caller alone until it lets it go: the adapter falls where
/// two make their shaders at once. A test that has it and asks again
/// waits for itself.
pub(crate) fn warp() -> Option<Gpu> {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory2, IDXGIAdapter, IDXGIFactory4};
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: plain creation calls on the software adapter, where there is one.
    unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory2(Default::default()).ok()?;
        let adapter = factory.EnumWarpAdapter::<IDXGIAdapter>().ok()?;
        let mut device: Option<ID3D12Device> = None;
        D3D12CreateDevice(&adapter, windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0, &mut device).ok()?;
        let device = device?;
        let queue = device
            .CreateCommandQueue::<ID3D12CommandQueue>(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() })
            .ok()?;
        let allocator = device.CreateCommandAllocator::<ID3D12CommandAllocator>(D3D12_COMMAND_LIST_TYPE_DIRECT).ok()?;
        let list = device
            .CreateCommandList::<_, _, ID3D12GraphicsCommandList>(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None::<&ID3D12PipelineState>)
            .ok()?;
        Some(Gpu { device, queue, list, _allocator: allocator, keep: Vec::new(), _one: one })
    }
}

impl Gpu {
    pub(crate) fn buffer(&mut self, bytes: u64, kind: D3D12_HEAP_TYPE, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: bytes,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let heap = D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() };
        let mut made: Option<ID3D12Resource> = None;
        // SAFETY: a plain creation into our own out value.
        unsafe { self.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }.unwrap();
        made.unwrap()
    }

    pub(crate) fn texture(&mut self, size: [u32; 2], format: DXGI_FORMAT, flags: D3D12_RESOURCE_FLAGS, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(size[0]),
            Height: size[1],
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: flags,
            ..Default::default()
        };
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let mut made: Option<ID3D12Resource> = None;
        // SAFETY: a plain creation into our own out value.
        unsafe { self.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }.unwrap();
        made.unwrap()
    }

    /// A texture of `format` holding `bytes` (`bpp` a pixel), readable by a compute shader.
    pub(crate) fn input(&mut self, size: [u32; 2], format: DXGI_FORMAT, bpp: usize, bytes: &[u8]) -> ID3D12Resource {
        assert_eq!(bytes.len(), size[0] as usize * size[1] as usize * bpp);
        let texture = self.texture(size, format, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
        let pitch = (size[0] as usize * bpp).next_multiple_of(256);
        let upload = self.buffer((pitch * size[1] as usize) as u64, D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_STATE_GENERIC_READ);
        // SAFETY: the buffer is mapped for its own length, written inside it, unmapped; the
        // copy is of resources of ours that live through the run.
        unsafe {
            let mut at = std::ptr::null_mut();
            upload.Map(0, None, Some(&mut at)).unwrap();
            for (y, row) in bytes.chunks(size[0] as usize * bpp).enumerate() {
                std::ptr::copy_nonoverlapping(row.as_ptr(), at.cast::<u8>().add(y * pitch), row.len());
            }
            upload.Unmap(0, None);
            let src = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&upload),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                        Offset: 0,
                        Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                            Format: format,
                            Width: size[0],
                            Height: size[1],
                            Depth: 1,
                            RowPitch: pitch as u32,
                        },
                    },
                },
            };
            let dst = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&texture),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            self.list.CopyTextureRegion(&dst, 0, 0, 0, &src, None);
            self.list.ResourceBarrier(&[crate::host::transition(&texture, D3D12_RESOURCE_STATE_COPY_DEST, READ)]);
        }
        self.keep.push(upload);
        texture
    }

    /// Closes the list, runs it and waits for it.
    pub(crate) fn run(&mut self) {
        // SAFETY: the list is closed, run and waited for on a fence and an event of ours.
        unsafe {
            self.list.Close().unwrap();
            let fence = self.device.CreateFence::<ID3D12Fence>(0, D3D12_FENCE_FLAG_NONE).unwrap();
            let lists = [Some(self.list.cast::<ID3D12CommandList>().unwrap())];
            self.queue.ExecuteCommandLists(&lists);
            self.queue.Signal(&fence, 1).unwrap();
            let event = windows::Win32::System::Threading::CreateEventW(None, false, false, windows::core::PCWSTR::null()).unwrap();
            fence.SetEventOnCompletion(1, event).unwrap();
            windows::Win32::System::Threading::WaitForSingleObject(event, 60_000);
            let _ = windows::Win32::Foundation::CloseHandle(event);
            assert_eq!(fence.GetCompletedValue(), 1, "the work did not finish");
        }
    }
}

impl Gpu {
    /// Runs the list and reads `textures` back, each in its state, `bpp` bytes a texel.
    pub(crate) fn bytes<const N: usize>(
        &mut self,
        textures: [(&ID3D12Resource, D3D12_RESOURCE_STATES); N],
        size: [u32; 2],
        bpp: usize,
    ) -> [Vec<u8>; N] {
        let backs = textures.map(|(texture, state)| {
            let pitch = (size[0] as usize * bpp).next_multiple_of(256);
            let bytes = (pitch * size[1] as usize) as u64;
            let buffer = self.buffer(bytes, D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_STATE_COPY_DEST);
            // SAFETY: an open list of ours; a live texture, and a buffer that holds its rows.
            unsafe {
                self.list.ResourceBarrier(&[crate::host::transition(texture, state, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
                let to = D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(&buffer),
                    Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                        PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                            Offset: 0,
                            Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                                Format: texture.GetDesc().Format,
                                Width: size[0],
                                Height: size[1],
                                Depth: 1,
                                RowPitch: pitch as u32,
                            },
                        },
                    },
                };
                self.list.CopyTextureRegion(&to, 0, 0, 0, &whole(texture), None);
            }
            (buffer, pitch)
        });
        self.run();
        backs.map(|(buffer, pitch)| {
            let mut at = std::ptr::null_mut();
            // SAFETY: the buffer is mapped for its own length and read inside it.
            unsafe {
                buffer.Map(0, None, Some(&mut at)).unwrap();
                let rows = std::slice::from_raw_parts(at.cast::<u8>(), pitch * size[1] as usize);
                let out = rows.chunks(pitch).flat_map(|row| row[..size[0] as usize * bpp].to_vec()).collect();
                buffer.Unmap(0, None);
                out
            }
        })
    }
}

// Adapted from Mandy 3926478e, crates/leonida-gpu/src/rr/water.rs
fn whole(texture: &ID3D12Resource) -> D3D12_TEXTURE_COPY_LOCATION {
    D3D12_TEXTURE_COPY_LOCATION {
        // SAFETY: the same pointer, not counted: a copy location does not own its resource.
        pResource: unsafe { std::mem::transmute_copy(texture) },
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
    }
}
