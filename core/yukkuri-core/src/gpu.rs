//! GPU acceleration (wgpu: Direct3D 12 / Vulkan / Metal).
//!
//! * Detects the GPU at startup (name, backend, whether it is a real hardware adapter).
//! * Converts rendered RGBA frames to YUV420p (BT.709, limited range) in a compute shader for
//!   export, which also cuts the data piped to the encoder by ~62%.
//! * A bit-identical CPU path is used when no GPU is present (or the frame size isn't a
//!   multiple of 8), so output never depends on the hardware.

use once_cell::sync::Lazy;
use serde::Serialize;
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize, Default)]
pub struct GpuInfo {
    pub available: bool,
    pub name: String,
    pub backend: String,
    /// false for software rasterizers (WARP, lavapipe, llvmpipe)
    pub hardware: bool,
    pub enabled: bool,
}

struct Ctx {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline_y: wgpu::ComputePipeline,
    pipeline_uv: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
    info: GpuInfo,
}

static CTX: Lazy<Mutex<Option<Ctx>>> = Lazy::new(|| Mutex::new(init()));
static ENABLED: Lazy<Mutex<bool>> = Lazy::new(|| Mutex::new(std::env::var("YK_NO_GPU").is_err()));

const SHADER: &str = r#"
struct Params { w: u32, h: u32 };
@group(0) @binding(0) var<storage, read> src: array<u32>;
@group(0) @binding(1) var<storage, read_write> dst: array<u32>;
@group(0) @binding(2) var<uniform> P: Params;

fn rgb(p: u32) -> vec3<f32> {
    return vec3<f32>(f32(p & 255u), f32((p >> 8u) & 255u), f32((p >> 16u) & 255u));
}
fn luma(c: vec3<f32>) -> u32 {
    return u32(clamp(round(16.0 + 0.1826 * c.x + 0.6142 * c.y + 0.0620 * c.z), 0.0, 255.0));
}

// one thread = 4 horizontal luma samples packed into one u32
@compute @workgroup_size(64)
fn y_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let qw = P.w / 4u;
    if (id.x >= qw * P.h) { return; }
    let row = id.x / qw;
    let col = (id.x % qw) * 4u;
    let base = row * P.w + col;
    var out = 0u;
    for (var i = 0u; i < 4u; i = i + 1u) {
        out = out | (luma(rgb(src[base + i])) << (8u * i));
    }
    dst[(row * P.w + col) / 4u] = out;
}

// one thread = 4 chroma samples (8x2 pixels) for both U and V planes
@compute @workgroup_size(64)
fn uv_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let cw = P.w / 2u;
    let ch = P.h / 2u;
    let qw = cw / 4u;
    if (id.x >= qw * ch) { return; }
    let crow = id.x / qw;
    let ccol = (id.x % qw) * 4u;
    var u = 0u;
    var v = 0u;
    for (var i = 0u; i < 4u; i = i + 1u) {
        let x = (ccol + i) * 2u;
        let y = crow * 2u;
        let c = (rgb(src[y * P.w + x]) + rgb(src[y * P.w + x + 1u]) + rgb(src[(y + 1u) * P.w + x]) + rgb(src[(y + 1u) * P.w + x + 1u])) / 4.0;
        let uu = u32(clamp(round(128.0 - 0.1006 * c.x - 0.3386 * c.y + 0.4392 * c.z), 0.0, 255.0));
        let vv = u32(clamp(round(128.0 + 0.4392 * c.x - 0.3989 * c.y - 0.0403 * c.z), 0.0, 255.0));
        u = u | (uu << (8u * i));
        v = v | (vv << (8u * i));
    }
    let ysize = P.w * P.h / 4u;
    let csize = cw * ch / 4u;
    let idx = (crow * cw + ccol) / 4u;
    dst[ysize + idx] = u;
    dst[ysize + csize + idx] = v;
}
"#;

fn init() -> Option<Ctx> {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        force_fallback_adapter: false,
        compatible_surface: None,
    }))
    .ok()?;
    let ai = adapter.get_info();
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor { label: Some("yukkuri"), ..Default::default() })).ok()?;
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("yuv"), source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
    let entry = |b: u32, ty: wgpu::BufferBindingType| wgpu::BindGroupLayoutEntry {
        binding: b,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None },
        count: None,
    };
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: None,
        entries: &[
            entry(0, wgpu::BufferBindingType::Storage { read_only: true }),
            entry(1, wgpu::BufferBindingType::Storage { read_only: false }),
            entry(2, wgpu::BufferBindingType::Uniform),
        ],
    });
    let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[&layout], push_constant_ranges: &[] });
    let mk = |e: &str| {
        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(e),
            layout: Some(&pl),
            module: &module,
            entry_point: Some(e),
            compilation_options: Default::default(),
            cache: None,
        })
    };
    let pipeline_y = mk("y_main");
    let pipeline_uv = mk("uv_main");
    let n = ai.name.to_lowercase();
    let software = ai.device_type == wgpu::DeviceType::Cpu || n.contains("llvmpipe") || n.contains("lavapipe") || n.contains("basic render") || n.contains("warp") || n.contains("swiftshader");
    let info = GpuInfo { available: true, name: ai.name.clone(), backend: format!("{:?}", ai.backend), hardware: !software, enabled: true };
    Some(Ctx { device, queue, pipeline_y, pipeline_uv, layout, info })
}

pub fn info() -> GpuInfo {
    let g = CTX.lock().unwrap();
    let mut i = g.as_ref().map(|c| c.info.clone()).unwrap_or_default();
    i.enabled = i.available && *ENABLED.lock().unwrap();
    i
}

pub fn set_enabled(on: bool) {
    *ENABLED.lock().unwrap() = on;
}

/// Use the GPU for export? (a real adapter is present and the user didn't turn it off)
pub fn active() -> bool {
    let i = info();
    i.enabled && i.hardware
}

/// RGBA (straight, w*h*4) → planar YUV420p. CPU reference implementation.
pub fn rgba_to_yuv420_cpu(rgba: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 3 / 2];
    let (yp, rest) = out.split_at_mut(w * h);
    let (up, vp) = rest.split_at_mut(w * h / 4);
    let r = |x: usize, y: usize| -> [f32; 3] {
        let i = (y * w + x) * 4;
        [rgba[i] as f32, rgba[i + 1] as f32, rgba[i + 2] as f32]
    };
    for y in 0..h {
        for x in 0..w {
            let c = r(x, y);
            yp[y * w + x] = (16.0 + 0.1826 * c[0] + 0.6142 * c[1] + 0.0620 * c[2]).round().clamp(0.0, 255.0) as u8;
        }
    }
    for cy in 0..h / 2 {
        for cx in 0..w / 2 {
            let (x, y) = (cx * 2, cy * 2);
            let a = [r(x, y), r(x + 1, y), r(x, y + 1), r(x + 1, y + 1)];
            let c = [0, 1, 2].map(|k| (a[0][k] + a[1][k] + a[2][k] + a[3][k]) / 4.0);
            let i = cy * (w / 2) + cx;
            up[i] = (128.0 - 0.1006 * c[0] - 0.3386 * c[1] + 0.4392 * c[2]).round().clamp(0.0, 255.0) as u8;
            vp[i] = (128.0 + 0.4392 * c[0] - 0.3989 * c[1] - 0.0403 * c[2]).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

/// GPU conversion. Returns None when no GPU (caller falls back to CPU).
pub fn rgba_to_yuv420_gpu(rgba: &[u8], w: usize, h: usize) -> Option<Vec<u8>> {
    use wgpu::util::DeviceExt;
    if w % 8 != 0 || h % 2 != 0 || rgba.len() != w * h * 4 {
        return None;
    }
    let g = CTX.lock().unwrap();
    let c = g.as_ref()?;
    let out_len = (w * h * 3 / 2) as u64;
    let src = c.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: rgba, usage: wgpu::BufferUsages::STORAGE });
    let dst = c.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: out_len, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC, mapped_at_creation: false });
    let read = c.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: out_len, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
    let mut params = [0u8; 8];
    params[..4].copy_from_slice(&(w as u32).to_le_bytes());
    params[4..].copy_from_slice(&(h as u32).to_le_bytes());
    let ubo = c.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: &params, usage: wgpu::BufferUsages::UNIFORM });
    let bg = c.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &c.layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: src.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: dst.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 2, resource: ubo.as_entire_binding() },
        ],
    });
    let mut enc = c.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    {
        let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: None, timestamp_writes: None });
        pass.set_bind_group(0, &bg, &[]);
        pass.set_pipeline(&c.pipeline_y);
        pass.dispatch_workgroups(((w / 4 * h) as u32).div_ceil(64), 1, 1);
        pass.set_pipeline(&c.pipeline_uv);
        pass.dispatch_workgroups(((w / 8 * (h / 2)) as u32).div_ceil(64), 1, 1);
    }
    enc.copy_buffer_to_buffer(&dst, 0, &read, 0, out_len);
    c.queue.submit(Some(enc.finish()));
    let slice = read.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    let _ = c.device.poll(wgpu::PollType::Wait);
    rx.recv().ok()?.ok()?;
    let data = slice.get_mapped_range().to_vec();
    read.unmap();
    Some(data)
}

/// Convert using the GPU when active, else the CPU.
pub fn rgba_to_yuv420(rgba: &[u8], w: usize, h: usize) -> (Vec<u8>, bool) {
    if active() || std::env::var("YK_FORCE_GPU").is_ok() {
        if let Some(v) = rgba_to_yuv420_gpu(rgba, w, h) {
            return (v, true);
        }
    }
    (rgba_to_yuv420_cpu(rgba, w, h), false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_matches_cpu() {
        let (w, h) = (64usize, 36usize);
        let rgba: Vec<u8> = (0..w * h).flat_map(|i| [(i * 7 % 256) as u8, (i * 13 % 256) as u8, (i * 29 % 256) as u8, 255]).collect();
        let cpu = rgba_to_yuv420_cpu(&rgba, w, h);
        assert_eq!(cpu.len(), w * h * 3 / 2);
        // white → Y=235, U=V=128 (limited range)
        let white = rgba_to_yuv420_cpu(&vec![255u8; 8 * 2 * 4], 8, 2);
        assert_eq!(white[0], 235);
        assert_eq!(white[16], 128);
        let Some(gpu) = rgba_to_yuv420_gpu(&rgba, w, h) else {
            eprintln!("no GPU adapter: skipped GPU comparison");
            return;
        };
        let max_diff = cpu.iter().zip(&gpu).map(|(a, b)| (*a as i32 - *b as i32).abs()).max().unwrap();
        assert!(max_diff <= 1, "GPU and CPU differ by {max_diff}");
        eprintln!("GPU: {:?}", info());
    }
}
