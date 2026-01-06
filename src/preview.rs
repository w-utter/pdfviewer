use crate::window::ControlFlow;
use crate::preview_cache::PdfPreviewCache;


pub struct Preview {
    interpreter_settings: hayro_interpret::InterpreterSettings,
    local_cache: PdfPreviewCache<(egui::epaint::TextureId, egui::Vec2)>,
}

impl Preview {
    pub fn new() -> Self {
        Self {
            interpreter_settings: Default::default(),
            local_cache: Default::default(),
        }
    }

    pub fn display(&mut self, ctx: &egui::Context, global_state: &mut crate::GlobalState<'_>, wgpu_ref: crate::window::WgpuRef<'_>) -> Option<ControlFlow> {
        let control_flow = None;
        egui::CentralPanel::default().show(ctx, |ui| {
            let total_height = global_state.preview_height(ctx);
            egui::ScrollArea::vertical().show_viewport(ui, |ui, area| {
                ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                    let height = if total_height > ui.available_height() {
                        total_height
                    } else {
                        ui.available_height()
                    };
                    ui.set_height(height);
                    ui.set_width(ui.available_width());
                    let style = ui.ctx().style();
                    let mut total_height = 0.;
                    'outer: for id in global_state.order.iter() {
                        let Some((pdf_id, section)) = global_state.sections.get(*id) else {
                            continue;
                        };

                        let Some((_, pdf, _, _)) = global_state.pdf.get(*pdf_id) else {
                            continue;
                        };

                        // missing something here
                        const LEEWAY: f32 = 50.;

                        for page_num in section.iter(pdf) {
                            let page = &pdf.pages()[page_num];
                            let (_, h) = page.render_dimensions();

                            let scaled_h = h;

                            if total_height + scaled_h + LEEWAY < area.min.y {
                                // too far up
                                total_height += scaled_h + style.spacing.item_spacing.y;
                                ui.allocate_space(egui::Vec2::new(0., scaled_h /*+ style.spacing.item_spacing.y*/));
                                continue;
                            } else if total_height - LEEWAY > area.max.y {
                                // too far down
                                break 'outer;
                            }

                            total_height += scaled_h + style.spacing.item_spacing.y;

                            let (texture_id, size) = self.local_cache.get_or_insert(*pdf_id, page_num, || {
                                let texture = global_state.cache.get_or_insert(*pdf_id, page_num, || {
                                    let page = &pdf.pages()[page_num];

                                    let render_settings = hayro::RenderSettings {
                                        y_scale: 1.,
                                        x_scale: 1.,
                                        width: None,
                                        height: None,
                                        bg_color: vello_cpu::color::palette::css::WHITE,
                                    };
                                    
                                    let pixmap = hayro::render(page, &self.interpreter_settings, &render_settings);
                                    let texture = crate::renderer::render_pixmap(&wgpu_ref.device, &wgpu_ref.queue, pixmap.width(), pixmap.height(), pixmap.data_as_u8_slice());

                                    texture
                                });

                                let (width, height) = (texture.width(), texture.height());

                                let view = texture.create_view(&Default::default());
                                use egui_wgpu::wgpu;
                                let id = wgpu_ref.renderer.register_native_texture_with_sampler_options(wgpu_ref.device, &view, wgpu::SamplerDescriptor { lod_min_clamp: 0., lod_max_clamp: 0., min_filter: wgpu::FilterMode::Linear, mag_filter: wgpu::FilterMode::Linear, ..Default::default()});

                                (id, egui::Vec2::new(width as _, height as _))
                            });

                            let image = egui::Image::new((texture_id, size));

                            ui.add(image);
                        }
                    }
                });
            })
        });
        control_flow
    }
}

