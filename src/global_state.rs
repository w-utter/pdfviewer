use std::sync::mpsc;
use crate::app::{PdfErr, DocumentSelection};
use std::path::PathBuf;
use std::sync::Arc;
use hayro::Pdf;
use crate::preview_cache::PdfPreviewCache;

// state shared between all windows
pub struct GlobalState<'a> {
    pub rt: &'a tokio::runtime::Runtime,
    pub pdf_tx: mpsc::Sender<(String, PathBuf, Result<(Pdf, Arc<Box<[u8]>>), PdfErr>)>,
    pub pdf_rx: mpsc::Receiver<(String, PathBuf, Result<(Pdf, Arc<Box<[u8]>>), PdfErr>)>,

    pub save_tx: mpsc::Sender<PathBuf>,
    pub save_rx: mpsc::Receiver<PathBuf>,

    pub existing_paths: Arc<lockfree::set::Set<PathBuf>>,
    pub pdf: Vec<(String, hayro::Pdf, PathBuf, Arc<Box<[u8]>>)>,
    pub sections: Vec<(usize, DocumentSelection)>,
    // stack for which section index goes where
    pub order: Vec<usize>,
    pub cache: PdfPreviewCache<egui_wgpu::wgpu::Texture>,
}

impl <'a> GlobalState<'a> {
    pub fn new(rt: &'a tokio::runtime::Runtime) -> Self {
        let (pdf_tx, pdf_rx) = mpsc::channel();
        let (save_tx, save_rx) = mpsc::channel();
        Self {
            rt,
            pdf_tx,
            pdf_rx,

            save_tx,
            save_rx,

            pdf: vec![],
            sections: vec![],
            order: vec![],
            cache: Default::default(),
            existing_paths: Default::default(),
        }
    }

    pub fn remove_document(&mut self, id: usize) {
        self.pdf.remove(id);
        let sections = self.sections.extract_if(.., |(i, _)| {
            if *i == id {
                true
            } else {
                if *i > id {
                    *i -= 1;
                }
                false
            }
        }).map(|(i, _)| i).collect::<std::collections::HashSet<_>>();
        self.order.retain_mut(|i| {
            if sections.contains(i) {
                false
            } else {
                let count = sections.iter().filter(|id| *i > **id).count();
                *i -= count;
                true
            }
        });
        self.cache.remove_pdf(id)
    }

    pub fn remove_section(&mut self, id: usize) {
        self.sections.remove(id);
        self.order.retain_mut(|i| {
            if *i == id {
                false
            } else {
                if *i > id {
                    *i -= 1;
                }
                true
            }
        })
    }

    pub fn swap_orders(&mut self, mut from: usize, to: usize) {
        if from == to {
            return;
        }

        if from < to {
            while from < to {
                self.order.swap(from, from + 1);
                from += 1;
            }
        } else {
            while from > to {
                self.order.swap(from - 1, from);
                from -= 1;
            }
        }
    }

    pub fn preview_height(&self, ctx: &egui::Context) -> f32 {
        let style = ctx.style();

        let mut height = 0.;

        for ord in self.order.iter() {
            let Some((pdf_num, section)) = self.sections.get(*ord) else {
                continue;
            };

            let Some((_, pdf, _, _)) = self.pdf.get(*pdf_num) else {
                continue;
            };

            for page_num in section.iter(pdf) {
                let page = &pdf.pages()[page_num];
                let (_, h) = page.render_dimensions();

                let scaled_height = h;
                height += scaled_height + style.spacing.item_spacing.y;
            }
        }
        height
    }

    // this was copied nearly 1:1 from https://github.com/J-F-Liu/lopdf/blob/main/examples/merge.rs
    pub fn save(&self, path: &std::path::Path) -> lopdf::Result<()> {
        use std::collections::{BTreeMap, HashSet, HashMap};
        let mut pdf_set = self.sections
            .iter()
            .map(|(id, _)| id)
            .collect::<HashSet<_, identity_hash::BuildIdentityHasher<usize>>>()
            .into_iter()
            .map(|id| Ok((id, lopdf::Document::load_mem(&self.pdf[*id].3)?)))
            .collect::<lopdf::Result<HashMap<_, _, identity_hash::BuildIdentityHasher<usize>>>>()?;

        let mut document_pages = BTreeMap::new();
        let mut document_objects = BTreeMap::new();

        let mut max_id = 1;

        for order in &self.order {
            let Some((pdf_id, section)) = self.sections.get(*order) else {
                continue;
            };

            let Some(document) = pdf_set.get_mut(pdf_id) else{
                continue;
            };

            document.renumber_objects_with(max_id);
            max_id = document.max_id + 1;

            let pages = document.get_pages();

            // + 1 here as thats what the library indexes by
            let pages = match section {
                DocumentSelection::Page(p) => pages.range(((*p + 1) as u32)..((p+2) as u32)),
                DocumentSelection::Range(r) => pages.range(((*r.start() + 1) as u32)..=((*r.end() + 1) as u32)),
                DocumentSelection::Document => pages.range(..),
            };

            pages.map(|(_, object_id)| {
                /*
                if first_object.is_none() {
                    first_object = Some(object_id);
                }
                */
                (object_id, document.get_object(*object_id).unwrap().to_owned())
            }).for_each(|(k, v)| {
                document_pages.insert(*k, v);
            });

            document_objects.extend(document.objects.clone());
        }

        let mut document = lopdf::Document::with_version("1.5");
        let mut catalog_object: Option<(lopdf::ObjectId, lopdf::Object)> = None;
        let mut pages_object: Option<(lopdf::ObjectId, lopdf::Object)> = None;

        for (object_id, object) in document_objects.into_iter() {
            // We have to ignore "Page" (as are processed later), "Outlines" and "Outline" objects
            // All other objects should be collected and inserted into the main Document
            match object.type_name().unwrap_or(b"") {
                b"Catalog" => {
                    // Collect a first "Catalog" object and use it for the future "Pages"
                    catalog_object = Some((
                        if let Some((id, _)) = catalog_object {
                            id
                        } else {
                            object_id
                        },
                        object,
                    ));
                }
                b"Pages" => {
                    // Collect and update a first "Pages" object and use it for the future "Catalog"
                    // We have also to merge all dictionaries of the old and the new "Pages" object
                    if let Ok(dictionary) = object.as_dict() {
                        let mut dictionary = dictionary.clone();
                        if let Some((_, ref object)) = pages_object {
                            if let Ok(old_dictionary) = object.as_dict() {
                                dictionary.extend(old_dictionary);
                            }
                        }

                        pages_object = Some((
                            if let Some((id, _)) = pages_object {
                                id
                            } else {
                                object_id
                            },
                            lopdf::Object::Dictionary(dictionary),
                        ));
                    }
                }
                b"Page" => {}     // Ignored, processed later and separately
                b"Outlines" => todo!(), // Ignored, not supported yet
                b"Outline" => todo!(),  // Ignored, not supported yet
                _ => {
                    document.objects.insert(object_id, object);
                }
            }
        }

        // Iter over all "Page" and collect with the parent "Pages" created before
        for (object_id, object) in document_pages.iter() {
            if let Ok(dictionary) = object.as_dict() {
                let mut dictionary = dictionary.clone();
                dictionary.set("Parent", pages_object.as_ref().unwrap().0);

                document.objects.insert(*object_id, lopdf::Object::Dictionary(dictionary));
            }
        }

        let (catalog_id, catalog_object) = catalog_object.unwrap();
        let (page_id, page_object) = pages_object.unwrap();

        // Build a new "Pages" with updated fields
        if let Ok(dictionary) = page_object.as_dict() {
            let mut dictionary = dictionary.clone();

            // Set new pages count
            dictionary.set("Count", document_pages.len() as u32);

            // Set new "Kids" list (collected from documents pages) for "Pages"
            dictionary.set(
                "Kids",
                document_pages.into_keys().map(|object_id| lopdf::Object::Reference(object_id))
                    .collect::<Vec<_>>(),
            );

            document.objects.insert(page_id, lopdf::Object::Dictionary(dictionary));
        }

        // Build a new "Catalog" with updated fields
        if let Ok(dictionary) = catalog_object.as_dict() {
            let mut dictionary = dictionary.clone();
            dictionary.set("Pages", page_id);
            dictionary.set("PageMode", "UseOutlines");
            dictionary.remove(b"Outlines"); // Outlines not supported in merged PDFs

            document.objects.insert(catalog_id, lopdf::Object::Dictionary(dictionary));
        }

        document.trailer.set("Root", catalog_id);

        // Update the max internal ID as wasn't updated before due to direct objects insertion
        document.max_id = document.objects.len() as u32;

        // Reorder all new Document objects
        document.renumber_objects();

        //Set any Bookmarks to the First child if they are not set to a page
        document.adjust_zero_pages();

        //Set all bookmarks to the PDF Object tree then set the Outlines to the Bookmark content map.
        if let Some(outline_id) = document.build_outline() {
            if let Ok(lopdf::Object::Dictionary(dict)) = document.get_object_mut(catalog_id) {
                dict.set("Outlines", lopdf::Object::Reference(outline_id));
            }
        }

        document.compress();

        document.save(path)?;
        Ok(())
    }
}

