pub struct PdfPreviewCache<T> {
    cache: std::collections::BTreeMap<PreviewIdx, T>,
}

impl <T> Default for PdfPreviewCache<T> {
    fn default() -> Self {
        Self {
            cache: Default::default()
        }
    }
}

impl <T> PdfPreviewCache<T> {
    pub fn get_or_insert(&mut self, pdf: usize, page: usize, f: impl FnOnce() -> T) -> T where T: Clone {
        let id = PreviewIdx {
            pdf,
            page,
        };

        if let Some(handle) = self.cache.get(&id) {
            handle.clone()
        } else {
            let handle = f();
            self.cache.insert(id, handle.clone());
            handle
        }
    }

    pub fn remove_pdf(&mut self, pdf: usize) {
        let tmp = core::mem::take(&mut self.cache);
        let filtered = tmp.into_iter().filter_map(|(mut k, v)| {
            if k.pdf == pdf {
                None
            } else {
                if k.pdf > pdf {
                    k.pdf -= 1;
                }
                Some((k, v))
            }
        }).collect::<std::collections::BTreeMap<_, _>>();
        let _ = core::mem::replace(&mut self.cache, filtered);
    }
}


#[derive(PartialEq, Eq)]
struct PreviewIdx {
    pdf: usize,
    page: usize,
}

use core::cmp::Ordering;
impl core::cmp::PartialOrd for PreviewIdx {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        match self.pdf.cmp(&other.pdf) {
            Ordering::Equal => Some(self.page.cmp(&other.page)),
            ord => Some(ord),
        }
    }
}

impl core::cmp::Ord for PreviewIdx {
    fn cmp(&self, other: &Self) -> Ordering {
        match self.pdf.cmp(&other.pdf) {
            Ordering::Equal => self.page.cmp(&other.page),
            ord => ord,
        }
    }
}
