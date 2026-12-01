//! Open, Place, Save As and Export panels.
//!
//! On macOS a blocking `NSSavePanel` / `NSOpenPanel` (`rfd::FileDialog`)
//! runs its own modal loop from inside winit's event handler. AppKit can
//! spin the default run-loop mode during that loop, which runs the events
//! winit queued meanwhile (mouse motion over the panel, say); those re-enter
//! winit's handler, which panics inside an `extern "C"` callback, and the app
//! aborts ("panic in a function that cannot unwind", under `save_file`).
//!
//! So on macOS the panel is a sheet on the window instead: it returns at
//! once, and the choice comes back through the ordinary event loop, picked
//! up by [`Studio::poll_file_dialog`] on a later frame. Elsewhere the
//! blocking dialogs work, and stay as they were (answered the same frame).

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};

use crate::app::Studio;
use zigzag::tr;

/// What to do with the path once it's chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Then {
    Open,
    Place,
    ImportReference,
    SaveAs,
    Export(&'static str),
}

/// A panel to show: the open kind, or the save kind.
pub(crate) struct Request {
    save: bool,
    filters: Vec<(String, Vec<String>)>,
    file_name: Option<String>,
    directory: Option<PathBuf>,
}

impl Request {
    pub fn open() -> Self {
        Self {
            save: false,
            filters: Vec::new(),
            file_name: None,
            directory: None,
        }
    }

    pub fn save() -> Self {
        Self {
            save: true,
            ..Self::open()
        }
    }

    pub fn filter(mut self, name: impl Into<String>, exts: &[&str]) -> Self {
        self.filters
            .push((name.into(), exts.iter().map(|e| e.to_string()).collect()));
        self
    }

    pub fn file_name(mut self, name: impl Into<String>) -> Self {
        self.file_name = Some(name.into());
        self
    }

    pub fn directory(mut self, dir: Option<PathBuf>) -> Self {
        self.directory = dir;
        self
    }

    /// The blocking dialog (not on macOS: see the module notes).
    #[cfg(not(any(target_os = "macos", target_os = "android")))]
    fn run(self) -> Option<PathBuf> {
        let mut d = rfd::FileDialog::new();
        for (name, exts) in &self.filters {
            d = d.add_filter(name, exts);
        }
        if let Some(n) = &self.file_name {
            d = d.set_file_name(n);
        }
        if let Some(dir) = &self.directory {
            d = d.set_directory(dir);
        }
        if self.save {
            d.save_file()
        } else {
            d.pick_file()
        }
    }

    /// A sheet on the window, answered later.
    #[cfg(target_os = "macos")]
    fn begin(self) -> Pin<Box<dyn Future<Output = Option<PathBuf>>>> {
        let mut d = rfd::AsyncFileDialog::new();
        for (name, exts) in &self.filters {
            d = d.add_filter(name, exts);
        }
        if let Some(n) = &self.file_name {
            d = d.set_file_name(n);
        }
        if let Some(dir) = &self.directory {
            d = d.set_directory(dir);
        }
        let path = |h: Option<rfd::FileHandle>| h.map(|h| h.path().to_path_buf());
        if self.save {
            let f = d.save_file();
            Box::pin(async move { path(f.await) })
        } else {
            let f = d.pick_file();
            Box::pin(async move { path(f.await) })
        }
    }
}

/// A panel on screen, or one answered and not yet acted on.
pub(crate) struct Pending {
    then: Then,
    answer: Answer,
    #[cfg(target_os = "android")]
    document: u32,
}

enum Answer {
    #[cfg(target_os = "android")]
    Android,
    #[cfg(not(target_os = "android"))]
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    Ready(Option<PathBuf>),
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Waiting(Pin<Box<dyn Future<Output = Option<PathBuf>>>>),
}

/// Wakes the UI when the sheet closes (the frame is idle until then).
struct Repaint(Option<eframe::egui::Context>);

impl Wake for Repaint {
    fn wake(self: Arc<Self>) {
        if let Some(ctx) = &self.0 {
            ctx.request_repaint();
        }
    }
}

impl Studio {
    /// Show a panel; `then` runs with the chosen path. Nothing happens while
    /// another is open.
    pub(crate) fn file_dialog(&mut self, req: Request, then: Then) {
        if self.file_dialog.is_some() {
            return;
        }
        #[cfg(target_os = "macos")]
        let answer = Answer::Waiting(req.begin());
        #[cfg(not(any(target_os = "macos", target_os = "android")))]
        let answer = Answer::Ready(req.run());
        #[cfg(target_os = "android")]
        let answer = {
            let extensions: Vec<String> = req
                .filters
                .iter()
                .flat_map(|(_, exts)| exts.iter().cloned())
                .collect();
            match crate::android_files::begin(
                req.save,
                then == Then::Export("exp"),
                req.file_name.as_deref().unwrap_or(""),
                &extensions,
            ) {
                Ok(()) => Answer::Android,
                Err(e) => {
                    self.status = tr!("Couldn't open file picker: {error}", error = e);
                    return;
                }
            }
        };
        self.file_dialog = Some(Pending {
            then,
            answer,
            #[cfg(target_os = "android")]
            document: self.session.rec,
        });
        self.poll_file_dialog();
    }

    /// A panel is open: the window is the panel's until it closes.
    pub(crate) fn file_dialog_open(&self) -> bool {
        self.file_dialog.is_some()
    }

    /// Act on the panel's answer once there is one.
    pub(crate) fn poll_file_dialog(&mut self) {
        let Some(mut p) = self.file_dialog.take() else {
            return;
        };
        let path = match &mut p.answer {
            #[cfg(not(target_os = "android"))]
            Answer::Ready(path) => path.take(),
            #[cfg(target_os = "android")]
            Answer::Android => match crate::android_files::poll() {
                Ok(Some(path)) => path,
                Ok(None) => {
                    self.file_dialog = Some(p);
                    if let Some(ctx) = &self.egui_ctx {
                        ctx.request_repaint_after(std::time::Duration::from_millis(100));
                    }
                    return;
                }
                Err(e) => {
                    self.status = tr!("Couldn't open file picker: {error}", error = e);
                    return;
                }
            },
            Answer::Waiting(f) => {
                let waker = Waker::from(Arc::new(Repaint(self.egui_ctx.clone())));
                match f.as_mut().poll(&mut Context::from_waker(&waker)) {
                    Poll::Ready(path) => path,
                    Poll::Pending => {
                        self.file_dialog = Some(p);
                        return;
                    }
                }
            }
        };
        let Some(path) = path else {
            return;
        };
        #[cfg(target_os = "android")]
        if p.then != Then::Open && p.document != self.session.rec {
            self.status =
                zigzag::i18n::tr("The active document changed while the file picker was open.")
                    .into();
            return;
        }
        match p.then {
            Then::Open => self.load(&path),
            Then::Place => self.place_svg(&path),
            Then::ImportReference => self.import_reference(&path),
            Then::SaveAs => {
                self.save(Some(&path));
            }
            Then::Export(ext) => {
                #[cfg(target_os = "android")]
                if ext == "exp" {
                    self.status = match crate::android_files::write_pair(&path, |stage| {
                        self.export_to(ext, stage)
                    }) {
                        Ok(name) => tr!("Exported {file}", file = name),
                        Err(e) => tr!(
                            "Couldn't export {file}: {error}",
                            file = path.display(),
                            error = e
                        ),
                    };
                    return;
                }
                #[cfg(target_os = "android")]
                let result = crate::android_files::write(&path, |stage| self.export_to(ext, stage));
                #[cfg(not(target_os = "android"))]
                let result = self.export_to(ext, &path);
                self.status = match result {
                    Ok(()) => tr!("Exported {file}", file = path.display()),
                    Err(e) => tr!(
                        "Couldn't export {file}: {error}",
                        file = path.display(),
                        error = e
                    ),
                };
            }
        }
        self.dirty = true;
    }
}

/// A completed encoding is staged beside the private snapshot. Only replace
/// that snapshot after the destination accepted the bytes.
#[cfg(any(target_os = "android", test))]
pub(crate) fn staged_write(
    target: &std::path::Path,
    encode: impl FnOnce(&std::path::Path) -> anyhow::Result<()>,
    publish: impl FnOnce(&std::path::Path, &std::path::Path) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let stage = target.with_extension("zigzag-part");
    let result = (|| {
        encode(&stage)?;
        publish(target, &stage)?;
        std::fs::rename(&stage, target)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&stage);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn encoding_failure_never_calls_provider_or_replaces_snapshot() {
        let dir =
            std::env::temp_dir().join(format!("zigzag-encode-failure-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("test.svg");
        std::fs::write(&target, b"original").unwrap();
        let result = staged_write(
            &target,
            |stage| {
                std::fs::write(stage, b"partial")?;
                anyhow::bail!("encoder failed")
            },
            |_, _| panic!("provider must not be called after encoding failed"),
        );
        assert!(result.is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"original");
        assert!(!target.with_extension("zigzag-part").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failed_publication_keeps_the_last_private_snapshot() {
        let dir = std::env::temp_dir().join(format!("zigzag-staged-write-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("test.svg");
        std::fs::write(&target, b"original").unwrap();
        let encode = |path: &std::path::Path| {
            std::fs::write(path, b"updated")?;
            Ok(())
        };
        assert!(staged_write(&target, encode, |_, _| anyhow::bail!("revoked grant")).is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"original");
        assert!(!target.with_extension("zigzag-part").exists());
        staged_write(&target, encode, |_, stage| {
            assert_eq!(std::fs::read(stage)?, b"updated");
            Ok(())
        })
        .unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"updated");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
