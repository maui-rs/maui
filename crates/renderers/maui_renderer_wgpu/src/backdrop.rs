//! Only frames with a backdrop filter use intermediate color targets.
//! Consecutive non-overlapping filters sample the same snapshot.
use maui::{ImageId, PaintBackdrop};
use std::{collections::HashMap, ops::Range};
use wgpu::util::DeviceExt;

pub(super) struct Backdrops {
    pipeline: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    targets: Vec<wgpu::TextureView>,
    fields: HashMap<ImageId, wgpu::TextureView>,
    draws: Vec<wgpu::BindGroup>,
}
impl Backdrops {
    pub(super) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Backdrop filter"),
            source: wgpu::ShaderSource::Wgsl(include_str!("backdrop.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Backdrop filter"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(format.into())],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: super::DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            pipeline,
            sampler,
            targets: Vec::new(),
            fields: HashMap::new(),
            draws: Vec::new(),
        }
    }

    pub(super) fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        scene: &maui::Scene,
    ) {
        let size = target.texture().size();
        self.draws.clear();
        if self
            .targets
            .first()
            .is_some_and(|v| v.texture().size() != size)
        {
            self.targets.clear();
        }
        let target_count = if scene.backdrops.first().map(|v| v.order)
            == scene.backdrops.last().map(|v| v.order)
        {
            1
        } else {
            2
        };
        while self.targets.len() < target_count {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("Backdrop source"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                texture_binding_view_dimension: None,
                view_formats: &[],
            });
            self.targets.push(texture.create_view(&Default::default()));
        }
        let mut previous = std::mem::take(&mut self.fields);
        let layout = self.pipeline.get_bind_group_layout(0);
        let mut batch = 0;
        for b in scene.batches() {
            let maui::PrimitiveBatch::Backdrops(range) = b else {
                continue;
            };
            let first = range.start;
            for i in range {
                let filter = &scene.backdrops[i];
                let field = self.fields.entry(filter.field.id).or_insert_with(|| {
                    previous
                        .remove(&filter.field.id)
                        .unwrap_or_else(|| upload(device, queue, filter))
                });
                let mut parameters = filter.uniforms(first == i);
                parameters[3][1] = size.width as f32;
                parameters[3][2] = size.height as f32;
                let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Backdrop parameters"),
                    contents: bytemuck::bytes_of(&parameters),
                    usage: wgpu::BufferUsages::UNIFORM,
                });
                let data = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("Backdrop"),
                    layout: &layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&self.targets[batch % 2]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(field),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Sampler(&self.sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: uniform.as_entire_binding(),
                        },
                    ],
                });
                self.draws.push(data);
            }
            batch += 1;
        }
    }
    pub(super) fn target(&self, index: usize) -> &wgpu::TextureView {
        &self.targets[index % 2]
    }
    pub(super) fn draw(&self, range: Range<usize>, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.pipeline);
        for group in &self.draws[range] {
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..4, 0..1);
        }
    }
}

fn upload(device: &wgpu::Device, queue: &wgpu::Queue, filter: &PaintBackdrop) -> wgpu::TextureView {
    let size = filter.field.size(0);
    device
        .create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("Backdrop field"),
                size: wgpu::Extent3d {
                    width: size.width.0 as u32,
                    height: size.height.0 as u32,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                texture_binding_view_dimension: None,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            filter.field.as_bytes(0).expect("validated field"),
        )
        .create_view(&Default::default())
}
