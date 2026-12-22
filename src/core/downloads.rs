//! Downloads of the current run. Nothing here is written to disk: the files
//! are the user's, the list goes away with the window.
use super::clean_label;
use std::path::PathBuf;

pub const VISIBLE_DOWNLOADS: usize = 5;
const MAX_FINISHED: usize = 50;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Progress {
    Active,
    Done,
    Canceled,
    Failed(&'static str),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Download {
    pub id: u32,
    /// Empty until a destination is chosen.
    pub path: PathBuf,
    pub name: String,
    pub received: u64,
    /// Zero when the server did not announce a size.
    pub total: u64,
    pub speed: u64,
    pub progress: Progress,
}

/// Most recent first.
#[derive(Default)]
pub struct Downloads(Vec<Download>);

impl Downloads {
    /// Returns true when a download starts or ends, which is worth a notice.
    pub fn update(&mut self, item: Download) -> bool {
        let Some(old) = self.0.iter_mut().find(|d| d.id == item.id) else {
            self.0.insert(0, item);
            let mut finished = 0;
            self.0.retain(|d| {
                finished += usize::from(d.progress != Progress::Active);
                d.progress == Progress::Active || finished <= MAX_FINISHED
            });
            return true;
        };
        // The cancellation that follows a failure must not hide its reason.
        if matches!(old.progress, Progress::Failed(_)) && item.progress == Progress::Canceled {
            return false;
        }
        let changed = old.progress != item.progress;
        *old = item;
        changed
    }

    pub fn get(&self, id: u32) -> Option<&Download> {
        self.0.iter().find(|d| d.id == id)
    }

    pub fn active(&self) -> usize {
        let active = |d: &&Download| d.progress == Progress::Active;
        self.0.iter().filter(active).count()
    }

    /// Active downloads stay visible even when newer ones have ended.
    pub fn visible(&self) -> impl Iterator<Item = &Download> {
        let (active, ended): (Vec<_>, Vec<_>) =
            self.0.iter().partition(|d| d.progress == Progress::Active);
        active.into_iter().chain(ended).take(VISIBLE_DOWNLOADS)
    }

    pub fn clear_finished(&mut self) {
        self.0.retain(|d| d.progress == Progress::Active);
    }
}

impl Download {
    /// None while the size is unknown.
    pub fn percent(&self) -> Option<u32> {
        (self.total > 0)
            .then(|| (self.received.min(self.total) as u128 * 100 / self.total as u128) as u32)
    }

    pub fn state(&self) -> String {
        match self.progress {
            Progress::Active => match self.percent() {
                Some(percent) => {
                    format!("{percent}% of {}, {}/s", size(self.total), size(self.speed))
                }
                None => format!("{}, {}/s", size(self.received), size(self.speed)),
            },
            Progress::Done => size(self.received),
            Progress::Canceled => "Canceled".to_owned(),
            Progress::Failed(reason) => reason.to_owned(),
        }
    }
}

fn size(bytes: u64) -> String {
    // Windows writes these binary units without the i.
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value >= 1023.95 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

/// A file name Windows accepts, with no folder part. The page chooses the
/// suggestion, so nothing in it may move the file or disguise its extension.
pub fn file_name(suggested: &str) -> String {
    let cleaned: String = clean_label(suggested, usize::MAX)
        .chars()
        .map(|c| if "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .collect();
    let cleaned = cleaned.trim_matches(['.', ' ']);
    let (stem, extension) = match cleaned.rsplit_once('.') {
        Some((stem, extension)) if extension.chars().count() <= 16 => (stem, Some(extension)),
        _ => (cleaned, None),
    };
    let mut stem: String = stem.chars().take(120).collect();
    let device = stem
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_uppercase();
    let numbered = |prefix| {
        device
            .strip_prefix(prefix)
            .is_some_and(|n: &str| n.chars().count() == 1 && !n.starts_with('0'))
    };
    if matches!(device.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || numbered("COM")
        || numbered("LPT")
    {
        stem.insert(0, '_');
    }
    if stem.is_empty() {
        stem.push_str("download");
    }
    match extension {
        Some(extension) => format!("{stem}.{extension}"),
        None => stem,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: u32, progress: Progress) -> Download {
        Download {
            id,
            path: PathBuf::new(),
            name: format!("file-{id}.zip"),
            received: 512,
            total: 1024,
            speed: 2048,
            progress,
        }
    }

    #[test]
    fn suggested_names_cannot_leave_the_folder_or_hide_their_type() {
        for (input, expected) in [
            ("report.pdf", "report.pdf"),
            ("..\\..\\Startup\\run.exe", "_.._Startup_run.exe"),
            ("C:/Windows/a.dll", "C__Windows_a.dll"),
            ("photo\u{202e}gpj.exe", "photogpj.exe"),
            ("invoice.pdf   .exe. . ", "invoice.pdf   .exe"),
            ("con.txt", "_con.txt"),
            ("COM1", "_COM1"),
            ("complete.txt", "complete.txt"),
            ("file.txt:hidden", "file.txt_hidden"),
            ("", "download"),
            ("...", "download"),
        ] {
            assert_eq!(file_name(input), expected, "{input:?}");
        }
        assert!(file_name(&"é".repeat(400)).chars().count() <= 120);
        assert!(file_name(&format!("{}.exe", "a".repeat(400))).ends_with(".exe"));
    }

    #[test]
    fn list_reports_transitions_and_keeps_active_items_visible() {
        let mut list = Downloads::default();
        assert!(list.update(item(1, Progress::Active)));
        assert!(!list.update(item(1, Progress::Active)));
        for id in 2..=70 {
            list.update(item(id, Progress::Active));
            assert!(list.update(item(id, Progress::Done)));
        }
        assert_eq!(list.active(), 1);
        assert_eq!(list.visible().next().unwrap().id, 1);
        assert_eq!(list.visible().count(), VISIBLE_DOWNLOADS);
        assert!(list.0.len() <= MAX_FINISHED + 2);
        list.clear_finished();
        assert_eq!(list.0.len(), 1);
        assert!(list.update(item(1, Progress::Failed("network"))));
        assert!(!list.update(item(1, Progress::Canceled)));
        assert_eq!(list.get(1).unwrap().state(), "network");
    }

    #[test]
    fn state_handles_unknown_and_exceeded_sizes() {
        let mut download = item(1, Progress::Active);
        assert_eq!(download.state(), "50% of 1.0 KB, 2.0 KB/s");
        download.received = u64::MAX;
        assert_eq!(download.percent(), Some(100));
        download.total = 0;
        download.received = 5 << 20;
        assert_eq!(download.state(), "5.0 MB, 2.0 KB/s");
    }
}
