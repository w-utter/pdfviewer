pub struct App {

}

use crate::window::ControlFlow;

#[derive(Debug)]
pub enum PdfErr {
    #[allow(unused)]
    Io(std::io::Error),
    #[allow(unused)]
    Pdf(hayro_syntax::LoadPdfError),
}

impl From<std::io::Error> for PdfErr {
    fn from(f: std::io::Error) -> Self {
        Self::Io(f)
    }
}

impl From<hayro_syntax::LoadPdfError> for PdfErr {
    fn from(f: hayro_syntax::LoadPdfError) -> Self {
        Self::Pdf(f)
    }
}

#[derive(Debug)]
pub enum DocumentSelection {
    Page(usize),
    Range(std::ops::RangeInclusive<usize>),
    Document,
}

impl DocumentSelection {
    pub fn iter(&self, pdf: &hayro::Pdf) -> DocumentSelectionIter {
        match self {
            Self::Page(p) => DocumentSelectionIter::Page(std::iter::once(*p)),
            Self::Range(r) => DocumentSelectionIter::Range(r.clone()),
            Self::Document => DocumentSelectionIter::Document(0..pdf.len()),
        }
    }
}

pub enum DocumentSelectionIter {
    Page(std::iter::Once<usize>),
    Range(std::ops::RangeInclusive<usize>),
    Document(std::ops::Range<usize>),
}

impl Iterator for DocumentSelectionIter {
    type Item = usize;
    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Page(p) => p.next(),
            Self::Range(r) => r.next(),
            Self::Document(d) => d.next(),
        }
    }
}

impl App {
    pub fn new() -> Self {
        Self {
        }
    }

    pub fn display(&mut self, ctx: &egui::Context, global_state: &mut crate::GlobalState<'_>) -> Option<ControlFlow> {
        if let Some((name, path, res)) = global_state.pdf_rx.try_recv().ok() {
            match res {
                Ok((pdf, bytes)) => {
                    global_state.pdf.push((name, pdf, path, bytes));
                }
                Err(e) => {
                    println!("err while opening file: {e:?}");
                }
            }
        }

        if let Some(save_path) = global_state.save_rx.try_recv().ok() {
            if let Err(e) = global_state.save(&save_path) {
                println!("err during saving: {e:?}");
            }
        }

        let mut ctrl_flow = None;
        egui::CentralPanel::default().show(ctx, |ui| {
            if ui.button("create preview window").clicked() {
                ctrl_flow = Some(ControlFlow::CreatePreview);
            }

            if ui.button("select pdf file(s)").clicked() {
                let task = rfd::AsyncFileDialog::new()
                    .add_filter("PDF Files", &["pdf"])
                    .pick_files(); 

                let pdf_tx = global_state.pdf_tx.clone();
                let existing = global_state.existing_paths.clone();
                global_state.rt.spawn(async move {
                    let Some(files) = task.await else {
                        return;
                    };

                    async fn read_pdf_file(file: &rfd::FileHandle) -> Result<(hayro::Pdf, std::sync::Arc<Box<[u8]>>), PdfErr> {
                        let path = file.path();
                        let bytes = tokio::fs::read(path).await?;

                        let bytes = bytes.into_boxed_slice();
                        use std::sync::Arc;
                        let data: Arc<Box<[u8]>> = Arc::from(bytes);
                        let pdf = hayro::Pdf::new(data.clone())?;

                        Ok((pdf, data))
                    }

                    for file in files {
                        let path = file.path().to_path_buf();
                        if existing.get(&path).is_some() {
                            continue;
                        }

                        let pdf_tx = pdf_tx.clone();
                        let existing = existing.clone();
                        tokio::task::spawn(async move {
                            let a = read_pdf_file(&file).await;
                            let _ = pdf_tx.send((file.file_name(), file.path().to_path_buf(), a));
                            let _ = existing.insert(path);
                        });
                    }
               });
            }

            if !global_state.sections.is_empty() {

                if ui.button("save as pdf").clicked() {
                    let task = rfd::AsyncFileDialog::new()
                        .add_filter("PDF Files", &["pdf"])
                        .save_file(); 

                    let save_tx = global_state.save_tx.clone();
                    global_state.rt.spawn(async move {
                        let Some(path) = task.await else {
                            return;
                        };
                        let _ = save_tx.send(path.into());
                    });
                }
            }

            ui.horizontal_top(|ui| {
                let mut remove_doc_idx = None;
                for (i, (name, pdf, _, _)) in global_state.pdf.iter().enumerate() {
                    let style = ui.style();
                    let _group = egui::Frame::menu(style).fill(style.visuals.extreme_bg_color).inner_margin(10.);
                    /*
                    let res = group.show(ui, |ui| {
                        ui.set_height(200.);
                        ui.set_width(200.);
                        ui.horizontal(|ui| {
                            ui.label(name);
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(&format!("{} pages", pdf.pages().len()));
                        });
                    });
                    */


                    let response = ui.add(egui::Label::new(name).sense(egui::Sense::click()));
                    ui.vertical(|ui| {
                        if ui.button("Remove").clicked() {
                            remove_doc_idx = Some(i);
                        };
                    });

                    response.context_menu(|ui| {
                        if ui.button("add page").clicked() {
                            for page in 0..pdf.pages().len() {
                                global_state.sections.push((i, DocumentSelection::Page(page)));
                                {
                                    let len = global_state.order.len();
                                    global_state.order.push(len);
                                }
                            }
                        } else if ui.button("add pages").clicked() {
                            //TODO: this instead could bring another menu that either
                            // - splits entire document by a specific amount (like below)
                            // - adds a specific range (just a singular start..end)
                            let range = 10;
                            let mut start = 0;
                            let pages = pdf.pages().len() - 1;
                            while start <= pages {
                                let split = core::cmp::min(start + range - 1, pages);
                                global_state.sections.push((i, DocumentSelection::Range(start..=split)));
                                {
                                    let len = global_state.order.len();
                                    global_state.order.push(len);
                                }
                                start += range;
                            }
                        } else if ui.button("add document").clicked() {
                            global_state.sections.push((i, DocumentSelection::Document));
                            {
                                let len = global_state.order.len();
                                global_state.order.push(len);
                            }
                        }
                    });
                }

                if let Some(to_remove) = remove_doc_idx {
                    global_state.remove_document(to_remove);
                }

                let mut remove_section_idx = None;



                let mut drag_to = None;
                let mut drag_from = None;


                let frame = egui::Frame::default().inner_margin(4.);
                let (_, _dropped_payload) = ui.dnd_drop_zone::<usize, ()>(frame, |ui| {
                    for (i, id) in global_state.order.iter().enumerate() {
                        let Some((pdf_id, section)) = global_state.sections.get(*id) else {
                            continue;
                        };

                        let item_id = egui::Id::new(("test", i));
                        let location = i;

                        let response = ui.dnd_drag_source(item_id, location, |ui| {
                            ui.label("test drop");
                        }).response;

                        if let (Some(pointer), Some(hovered_payload)) = (
                            ui.input(|i| i.pointer.interact_pos()),
                            response.dnd_hover_payload::<usize>(),
                        ) {
                            let rect = response.rect;

                            let stroke = egui::Stroke::new(1.0, egui::Color32::WHITE);
                            let _insert_row_idx = if *hovered_payload == i {
                                // We are dragged onto ourselves
                                ui.painter().hline(rect.x_range(), rect.center().y, stroke);
                                i
                            } else if pointer.y < rect.center().y {
                                // Above us
                                ui.painter().hline(rect.x_range(), rect.top(), stroke);
                                i
                            } else {
                                // Below us
                                ui.painter().hline(rect.x_range(), rect.bottom(), stroke);
                                i + 1
                            };

                            if let Some(dragged_payload) = response.dnd_release_payload::<usize>() {
                                // The user dropped onto this item.
                                drag_from = Some(*dragged_payload);
                                drag_to = Some(i);
                            }
                        }

                        let style = ui.style();
                        let group = egui::Frame::menu(style).fill(style.visuals.extreme_bg_color);

                        let _res = group.show(ui, |ui| {
                            ui.label(&format!("{section:?}"));

                            ui.vertical(|ui| {
                                if ui.button("remove").clicked() {
                                    remove_section_idx = Some(*id);
                                }


                                if i != 0 && ui.button("-").clicked() {
                                    drag_from = Some(i);
                                    drag_to = Some(i - 1);
                                }

                                if i != global_state.order.len() - 1 && ui.button("+").clicked() {
                                    drag_from = Some(i);
                                    drag_to = Some(i + 1);
                                }

                                ui.label(&format!("pdf: {pdf_id}"));
                            });
                        });
                    }
                });

                if let (Some(from), Some(to)) = (drag_from, drag_to) {
                    global_state.swap_orders(from, to);
                }

                if let Some(to_remove) = remove_section_idx {
                    global_state.remove_section(to_remove);
                }
            });
        });

        ctrl_flow
    }
}
