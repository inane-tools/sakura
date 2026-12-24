//! Sakura: the window's own rounded corners, outline and shadow, drawn over a finished frame. GPUI clips to
//! rectangles only, so whatever reaches a corner would otherwise be drawn into it.
use bytemuck::{Pod, Zeroable};
use std::sync::Mutex;

/// All lengths are in the screen's pixels.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct WindowFrame {
    /// Left, top, right and bottom of the window without its shadow.
    pub area: [f32; 4],
    /// Top left, top right, bottom right and bottom left.
    pub radii: [f32; 4],
    /// Red, green, blue and how opaque.
    pub line: [f32; 4],
    pub line_width: f32,
    /// How far the shadow reaches, and how dark it is at the window.
    pub shadow: f32,
    pub strength: f32,
    pub _pad: f32,
}

static FRAME: Mutex<Option<WindowFrame>> = Mutex::new(None);

/// The frame of the app's one window, from its next drawing on. None leaves the window as it is.
pub fn set_window_frame(frame: Option<WindowFrame>) {
    *FRAME.lock().unwrap() = frame;
}

const SHADER: &str = r#"
struct Frame {
    area: vec4<f32>,
    radii: vec4<f32>,
    line: vec4<f32>,
    line_width: f32,
    shadow: f32,
    strength: f32,
    pad: f32,
}
@group(0) @binding(0) var<uniform> frame: Frame;

@vertex
fn corners(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(i & 1u) * 4.0 - 1.0, f32(i >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}

// How far a pixel is outside the window. Negative inside.
fn outside(at: vec2<f32>) -> f32 {
    let reach = (frame.area.zw - frame.area.xy) / 2.0;
    let offset = at - (frame.area.xy + reach);
    let sides = select(frame.radii.xw, frame.radii.yz, offset.x > 0.0);
    let radius = select(sides.x, sides.y, offset.y > 0.0);
    let past = abs(offset) - reach + radius;
    return length(max(past, vec2<f32>(0.0))) + min(max(past.x, past.y), 0.0) - radius;
}

@fragment
fn cut(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let kept = clamp(0.5 - outside(at.xy), 0.0, 1.0);
    if kept >= 1.0 {
        discard;
    }
    return vec4<f32>(0.0, 0.0, 0.0, kept);
}

@fragment
fn edge(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let d = outside(at.xy);
    let kept = clamp(0.5 - d, 0.0, 1.0);
    let line = kept * clamp(0.5 + d + frame.line_width, 0.0, 1.0) * frame.line.a;
    var dark = 0.0;
    if frame.shadow > 0.0 {
        let near = clamp(1.0 - max(d, 0.0) / frame.shadow, 0.0, 1.0);
        dark = (1.0 - kept) * frame.strength * pow(near, 2.2);
    }
    let alpha = line + dark;
    if alpha <= 0.0 {
        discard;
    }
    return vec4<f32>(frame.line.rgb * line, alpha);
}
"#;

pub(crate) struct FramePainter {
    cut: wgpu::RenderPipeline,
    edge: wgpu::RenderPipeline,
    buffer: wgpu::Buffer,
    group: wgpu::BindGroup,
}

impl FramePainter {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("window_frame"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("window_frame"),
            size: size_of::<WindowFrame>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("window_frame"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("window_frame"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("window_frame"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |entry: &str, blend: wgpu::BlendState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("corners"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        // Keeps what is there only as much as the shader's opacity says.
        let keep = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::SrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        Self {
            cut: pipeline(
                "cut",
                wgpu::BlendState {
                    color: keep,
                    alpha: keep,
                },
            ),
            edge: pipeline("edge", wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            buffer,
            group,
        }
    }

    pub fn draw(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
    ) {
        let Some(frame) = *FRAME.lock().unwrap() else {
            return;
        };
        queue.write_buffer(&self.buffer, 0, bytemuck::bytes_of(&frame));
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("window_frame"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            ..Default::default()
        });
        pass.set_bind_group(0, &self.group, &[]);
        for pipeline in [&self.cut, &self.edge] {
            pass.set_pipeline(pipeline);
            pass.draw(0..3, 0..1);
        }
    }
}
