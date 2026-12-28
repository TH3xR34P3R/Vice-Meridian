// Adapted from Mandy 3926478e, crates/leonida-gpu/src/upscaler_clean/tests.rs
use super::*;
use super::software::{Gpu, half, to_half, warp};

const COUNTS: usize = 3;
const NAN: f32 = f32::NAN;
const INF: f32 = f32::INFINITY;
const RGBA32: DXGI_FORMAT = DXGI_FORMAT_R32G32B32A32_FLOAT;

/// `bytes` (`bpp` a texel) of `format` through the pass as [`record`] has it, `render` of them the picture: what the copy
/// holds, and what was counted.
fn through(gpu: &mut Gpu, kind: Kind, format: DXGI_FORMAT, size: [u32; 2], render: [u32; 2], bpp: usize, bytes: &[u8]) -> (Vec<u8>, [u32; COUNTS]) {
    let device = gpu.device.clone();
    let shader = format!("#define TEST_COUNTS 1\n{SHADER}");
    let pass = Pass::build(&device, &shader, true).expect("the instrumented pass");
    let count = buffer(&device, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COMMON).unwrap();
    let read_back = buffer(&device, D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST).unwrap();
    let key = Key { kind, queue: 0, format: float_format(format).expect("a format of floats"), size };
    let given = gpu.input(size, format, bpp, bytes);
    let job = Job { given, copy: texture(&device, key).expect("the copy"), key };
    let constants = job.constants(render);
    let table = pass.write_views(&device, &job, 4);
    let unordered = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
    let l = &gpu.list;
    // SAFETY: an open list of ours; everything named lives until it has run, in `Gpu::bytes`.
    unsafe {
        l.ResourceBarrier(&[transition(&job.copy, REST, unordered)]);
        l.SetDescriptorHeaps(&[Some(pass.views.clone())]);
        l.SetComputeRootSignature(&pass.root);
        l.SetPipelineState(&pass.pipeline);
        l.SetComputeRootUnorderedAccessView(2, count.GetGPUVirtualAddress());
        l.SetComputeRoot32BitConstants(0, CONSTANTS as u32, constants.as_ptr().cast(), 0);
        l.SetComputeRootDescriptorTable(1, table);
        l.Dispatch(job.groups()[0], job.groups()[1], 1);
        l.ResourceBarrier(&[transition(&job.copy, unordered, REST), transition(&count, unordered, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
        l.CopyBufferRegion(&read_back, 0, &count, 0, (COUNTS * 4) as u64);
    }
    let [out] = gpu.bytes([(&job.copy, REST)], size, bpp);
    // SAFETY: gpu.bytes has waited on this list's fence. No further GPU writes can race this map.
    let counts = unsafe {
        let mut mapped = std::ptr::null_mut();
        read_back.Map(0, Some(&D3D12_RANGE { Begin: 0, End: COUNTS * 4 }), Some(&mut mapped)).unwrap();
        assert!(!mapped.is_null());
        let counts = mapped.cast::<[u32; COUNTS]>().read_unaligned();
        read_back.Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }));
        counts
    };
    (out, counts)
}

const SIDE: usize = 24;
type Picture = Vec<[f32; 4]>;

fn at(x: usize, y: usize) -> usize {
    y * SIDE + x
}

/// [`through`] for a square picture of [`SIDE`], `render` of it the title's picture.
fn cleaned(kind: Kind, picture: &Picture, render: [u32; 2]) -> Option<(Picture, [u32; COUNTS])> {
    let mut gpu = warp()?;
    let bytes: Vec<u8> = picture.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
    let (out, counts) = through(&mut gpu, kind, RGBA32, [SIDE as u32; 2], render, 16, &bytes);
    let floats: Vec<f32> = out.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
    Some((floats.chunks_exact(4).map(|c| c.try_into().unwrap()).collect(), counts))
}

const WHOLE: [u32; 2] = [SIDE as u32; 2];
const ROAD: [f32; 4] = [40.0, 30.0, 20.0, 1.0];

#[test]
fn a_broken_colour_takes_the_mean_of_the_sound_ones_around_it() {
    let mut picture = vec![ROAD; SIDE * SIDE];
    for (x, y, broken) in [
        (4, 4, [NAN, 30.0, 20.0, 1.0]),
        (10, 4, [40.0, INF, 20.0, 1.0]),
        (16, 4, [40.0, 30.0, -INF, 1.0]),
        (4, 14, [NAN; 4]),
        // The corners and an edge.
        (0, 0, [NAN; 4]),
        (SIDE - 1, 0, [INF; 4]),
        (0, SIDE - 1, [-INF; 4]),
        (SIDE - 1, SIDE - 1, [NAN; 4]),
        (12, SIDE - 1, [INF, 0.0, 0.0, 1.0]),
    ] {
        picture[at(x, y)] = broken;
    }
    // A lone spark beside one: not made wider, and left alone itself.
    let spark = [65504.0, 65504.0, 65504.0, 1.0];
    picture[at(5, 4)] = spark;
    let Some((seen, counts)) = cleaned(Kind::Colour, &picture, WHOLE) else { return };
    let mut wanted = vec![ROAD; SIDE * SIDE];
    wanted[at(5, 4)] = spark;
    // (A broken alpha is 0.)
    for (x, y) in [(4, 14), (0, 0), (SIDE - 1, 0), (0, SIDE - 1), (SIDE - 1, SIDE - 1)] {
        wanted[at(x, y)][3] = 0.0;
    }
    assert_eq!(seen, wanted);
    assert_eq!(counts, [9, 5, 0], "each once, and those of the upper half");
}

#[test]
fn a_whole_broken_neighbourhood_is_filled_from_further_away_or_is_black() {
    let mut picture = vec![ROAD; SIDE * SIDE];
    for y in 5..8 {
        for x in 5..8 {
            picture[at(x, y)] = [NAN, 1.0, 1.0, 1.0];
        }
    }
    let Some((seen, counts)) = cleaned(Kind::Colour, &picture, WHOLE) else { return };
    assert_eq!(seen, vec![ROAD; SIDE * SIDE], "the middle one's sound ones are two texels away");
    assert_eq!(counts, [9, 9, 0]);
    let (seen, counts) = cleaned(Kind::Colour, &vec![[NAN; 4]; SIDE * SIDE], WHOLE).unwrap();
    assert_eq!(seen, vec![[0.0; 4]; SIDE * SIDE], "nothing sound to take");
    assert_eq!(counts, [(SIDE * SIDE) as u32, (SIDE * SIDE / 2) as u32, 0]);
}

#[test]
fn the_dark_beside_a_spark_stays_as_dark() {
    let dark = [1.0 / 1024.0, 1.0 / 2048.0, 0.0, 1.0];
    let mut picture = vec![dark; SIDE * SIDE];
    picture[at(9, 9)] = [NAN, 0.0, 0.0, 1.0];
    picture[at(10, 9)] = [65504.0, 65504.0, 65504.0, 1.0];
    let Some((seen, _)) = cleaned(Kind::Colour, &picture, WHOLE) else { return };
    assert_eq!(seen[at(9, 9)], dark);
}

#[test]
fn what_lies_past_the_picture_is_not_taken_into_it_nor_counted() {
    let render = [16, 12];
    let left_there = [900.0, 900.0, 900.0, 1.0];
    let mut picture: Picture =
        (0..SIDE * SIDE).map(|i| if i % SIDE < 16 && i / SIDE < 12 { ROAD } else { left_there }).collect();
    picture[at(15, 11)] = [NAN, 0.0, 0.0, 1.0];
    picture[at(20, 20)] = [NAN, 0.0, 0.0, 1.0];
    let Some((seen, counts)) = cleaned(Kind::Colour, &picture, render) else { return };
    assert_eq!(seen[at(15, 11)], ROAD);
    assert_eq!(seen[at(20, 5)], left_there, "copied all the same");
    assert!(seen.iter().flatten().all(|v| v.is_finite()));
    assert_eq!(counts, [1, 0, 0]);
}

#[test]
fn a_broken_vector_is_0_by_component_and_takes_nothing_from_its_neighbours() {
    let still = [-3.0, 2.0, 0.0, 1.0];
    let mut picture = vec![still; SIDE * SIDE];
    picture[at(3, 3)][0] = NAN;
    picture[at(0, 0)][1] = INF;
    picture[at(23, 23)][0] = -INF;
    let Some((seen, counts)) = cleaned(Kind::Vectors, &picture, WHOLE) else { return };
    picture[at(3, 3)][0] = 0.0;
    picture[at(0, 0)][1] = 0.0;
    picture[at(23, 23)][0] = 0.0;
    assert_eq!(seen, picture);
    assert_eq!(counts, [0, 0, 3]);
}

/// Every half that is a number, each negative one and each too small for the shader's own arithmetic among them.
fn halves() -> Vec<u8> {
    let sound = |v: u16| if half(v).is_finite() { v } else { to_half(1.0) };
    (0..=u16::MAX).flat_map(|v| sound(v).to_le_bytes()).collect()
}

#[test]
fn a_sound_picture_goes_through_to_the_bit() {
    let Some(mut gpu) = warp() else { return };
    let rgba = halves();
    let (seen, counts) = through(&mut gpu, Kind::Colour, DXGI_FORMAT_R16G16B16A16_FLOAT, [128, 128], [128, 128], 8, &rgba);
    assert!(seen == rgba, "RGBA16F");
    assert_eq!(counts, [0; COUNTS]);
    drop(gpu);

    let mut gpu = warp().unwrap();
    let (seen, counts) = through(&mut gpu, Kind::Vectors, DXGI_FORMAT_R16G16_FLOAT, [256, 128], [256, 128], 4, &rgba);
    assert!(seen == rgba, "RG16F");
    assert_eq!(counts, [0; COUNTS]);
    drop(gpu);

    // Each value of the 11 and 10 bit floats (an exponent of 31 is none).
    let packed: Vec<u8> = (0..2048u32)
        .flat_map(|v| {
            let (red, blue) = (if v >> 6 == 31 { 0 } else { v }, v & 1023);
            let blue = if blue >> 5 == 31 { 0 } else { blue };
            (red | red << 11 | blue << 22).to_le_bytes()
        })
        .collect();
    let mut gpu = warp().unwrap();
    let (seen, counts) = through(&mut gpu, Kind::Colour, DXGI_FORMAT_R11G11B10_FLOAT, [64, 32], [64, 32], 4, &packed);
    assert!(seen == packed, "R11G11B10F");
    assert_eq!(counts, [0; COUNTS]);
}

#[test]
fn a_broken_texel_of_an_11_bit_colour_is_filled() {
    let Some(mut gpu) = warp() else { return };
    // 1 in each channel, and one texel of infinities.
    let one = 0x3C0u32 | 0x3C0 << 11 | 0x1E0 << 22;
    let mut texels = vec![one; 64];
    texels[27] = 0x7C0 | 0x7C0 << 11 | 0x3E0 << 22;
    let bytes: Vec<u8> = texels.iter().flat_map(|v| v.to_le_bytes()).collect();
    let (seen, counts) = through(&mut gpu, Kind::Colour, DXGI_FORMAT_R11G11B10_FLOAT, [8, 8], [8, 8], 4, &bytes);
    assert!(seen.chunks_exact(4).all(|b| b == one.to_le_bytes()));
    assert_eq!(counts, [1, 1, 0]);
}

#[test]
fn only_explicit_one_enables_cleanup() {
    assert!(enabled(Some("1")));
    for value in [None, Some(""), Some("0"), Some("off"), Some("true"), Some("2")] {
        assert!(!enabled(value));
    }
}

#[test]
fn only_floats_are_copied() {
    for (made, seen) in [
        (DXGI_FORMAT_R11G11B10_FLOAT, DXGI_FORMAT_R11G11B10_FLOAT),
        (DXGI_FORMAT_R16G16B16A16_TYPELESS, DXGI_FORMAT_R16G16B16A16_FLOAT),
        (DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R16G16B16A16_FLOAT),
        (DXGI_FORMAT_R32G32B32A32_TYPELESS, DXGI_FORMAT_R32G32B32A32_FLOAT),
        (DXGI_FORMAT_R16G16_TYPELESS, DXGI_FORMAT_R16G16_FLOAT),
        (DXGI_FORMAT_R32G32_FLOAT, DXGI_FORMAT_R32G32_FLOAT),
    ] {
        assert_eq!(float_format(made), Some(seen), "{made:?}");
    }
    for other in [
        DXGI_FORMAT_R8G8B8A8_UNORM,
        DXGI_FORMAT_R10G10B10A2_UNORM,
        DXGI_FORMAT_R16G16B16A16_UNORM,
        DXGI_FORMAT_R16G16_SNORM,
        DXGI_FORMAT_R16G16_UNORM,
        DXGI_FORMAT_R9G9B9E5_SHAREDEXP,
        DXGI_FORMAT_R32_UINT,
    ] {
        assert_eq!(float_format(other), None, "{other:?}");
    }
}

#[test]
fn a_copy_requires_the_same_input_queue_format_and_exact_dimensions() {
    let key = |kind, queue, size| Key { kind, queue, format: DXGI_FORMAT_R16G16_FLOAT, size };
    let made = key(Kind::Vectors, 0, [1707, 960]);
    assert!(made.serves(made));
    assert!(!made.serves(key(Kind::Vectors, 0, [1706, 960])), "narrower by one pixel");
    assert!(!made.serves(key(Kind::Vectors, 0, [1707, 959])), "shorter by one row");
    assert!(!made.serves(key(Kind::Vectors, 0, [1707, 961])), "a larger one");
    assert!(!made.serves(key(Kind::Vectors, 0, [853, 480])), "far smaller: the memory goes back");
    assert!(!made.serves(key(Kind::Colour, 0, [1707, 960])));
    assert!(!made.serves(key(Kind::Vectors, 1, [1707, 960])), "a list of the other queue may run at the same time");
    assert!(!made.serves(Key { format: DXGI_FORMAT_R32G32_FLOAT, ..made }));
    assert!(made.same_place(key(Kind::Vectors, 0, [853, 480])), "and is replaced by it");
}

#[test]
fn production_pipeline_needs_no_counter_buffer() {
    let Some(gpu) = warp() else { return };
    Pass::new(&gpu.device).expect("the production pass without test instrumentation");
}

/// What one picture takes at 1440p with DLSS Quality, by the software adapter's sizes.
#[test]
fn the_copies_of_a_1440p_picture_at_quality_take_under_21_mb() {
    let Some(gpu) = warp() else { return };
    let of = |kind, format| {
        let key = Key { kind, queue: 0, format, size: [1707, 960] };
        allocated(&gpu.device, &texture(&gpu.device, key).unwrap())
    };
    let vectors = of(Kind::Vectors, DXGI_FORMAT_R16G16_FLOAT);
    let [wide, packed] = [DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R11G11B10_FLOAT].map(|f| of(Kind::Colour, f) + vectors);
    println!("RGBA16F colour: {wide} bytes, R11G11B10F: {packed} bytes, both with the vectors");
    assert!(packed < wide && wide < 21_000_000, "{wide} {packed}");
}

#[test]
fn descriptors_are_reused_only_after_the_list_retires() {
    static AVAILABLE: AtomicU32 = AtomicU32::new(3);
    let first = ViewLease::take(&AVAILABLE).unwrap();
    let second = ViewLease::take(&AVAILABLE).unwrap();
    assert_eq!([first.first, second.first], [0, FRAME_VIEWS]);
    assert!(ViewLease::take(&AVAILABLE).is_none());
    drop(first);
    let reused = ViewLease::take(&AVAILABLE).unwrap();
    assert_eq!(reused.first, 0);
    assert!(ViewLease::take(&AVAILABLE).is_none());
}

// Adapted from Mandy 3926478e, crates/leonida-gpu/src/firefly.rs
fn buffer(device: &ID3D12Device, kind: D3D12_HEAP_TYPE, flags: D3D12_RESOURCE_FLAGS, state: D3D12_RESOURCE_STATES) -> windows::core::Result<ID3D12Resource> {
    let heap = D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: 256,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: flags,
        ..Default::default()
    };
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: plain creation of a buffer (zeroed: a committed resource).
    unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made)? };
    let made = made.ok_or_else(windows::core::Error::empty)?;
    crate::hostmem::committed(crate::hostmem::Pool::Sharpen, &heap, &made);
    Ok(made)
}
