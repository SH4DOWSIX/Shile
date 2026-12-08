//! The app-wide previews (Phase 4 task 3): what the preview pane shows for a file's contents
//! (text and code, Markdown, SVG pictures) and the summary of a selected folder; for an archive
//! what's in it, and the files in there too ([`packed`], Phase 6 task 2d).
//!
//! Files are read and folders listed on three helper threads ([`worker`]): one for local files, one
//! for files across the network and one for archives, so neither a slow server nor unpacking can
//! hold up the others; the UI thread never touches the disk. What they make ([`reading`]) is kept
//! here for the few files looked at last, and every view redraws when a new one arrives
//! ([`observe`]).
//!
//! Pictures of other kinds (photos, and whatever else Windows makes thumbnails for) come from
//! [`crate::thumbnails`] instead. Files Windows has a previewer for (PDF, Office…) are only
//! looked up here ([`Preview::Handler`]); [`crate::live_preview`] shows them.
//!
//! After Shile changes anything in a folder, what's kept for that folder is forgotten: a change
//! can matter without touching a file's size or date (unblocking a download, hiding an item), and
//! a file blocked again must never keep a live preview from before.

mod packed;
mod reading;
mod worker;

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use futures::StreamExt as _;
use gpui::SharedString;
use gpui::{
    App, AppContext as _, Context, Entity, Global, HighlightStyle, Hsla, RenderImage, Subscription,
};
use gpui_base::text::CodeBlock;
use shile_core::archive::Outline;
use shile_core::thumbnails::FileStamp;
use shile_core::{FsError, Visibility};
use shile_formats::highlight::{self, Budget, Language, Span, Token};
use shile_formats::kind::Kind;
use shile_ui::theme::SyntaxColors;

use worker::Worker;

use crate::archives::{self, look::Look, password};

/// How many previews are kept.
const KEEP: usize = 24;

/// What a preview is of.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Subject {
    /// A file's contents, previewed as its kind says.
    File { stamp: FileStamp, kind: Kind },
    /// An archive's contents.
    Archive {
        stamp: FileStamp,
        /// How many passwords had been typed: it may have been locked before the last.
        passwords: u64,
    },
    /// A file packed in an archive.
    Packed {
        stamp: FileStamp,
        kind: Kind,
        /// The archive's own size and date, when it was read.
        archive: Option<(u64, Option<SystemTime>)>,
        passwords: u64,
    },
    /// What's directly inside a folder, counting only what the list would show.
    Folder {
        path: PathBuf,
        modified: Option<SystemTime>,
        visibility: Visibility,
    },
}

impl Subject {
    /// The contents of the archive `stamp`.
    pub fn archive(stamp: FileStamp) -> Self {
        Self::Archive {
            stamp,
            passwords: password::typed(),
        }
    }

    /// The file `stamp`, packed in an archive.
    pub fn packed(stamp: FileStamp, kind: Kind) -> Self {
        Self::Packed {
            archive: archives::version(&stamp.path),
            stamp,
            kind,
            passwords: password::typed(),
        }
    }

    /// Whether making it means reading an archive.
    fn needs_archive(&self) -> bool {
        match self {
            Self::File { .. } => false,
            Self::Archive { .. } | Self::Packed { .. } => true,
            Self::Folder { path, .. } => archives::inside(path),
        }
    }

    /// Whether `changed` touched it, or the archive it's in.
    fn touched_by(&self, changed: &crate::file_ops::ChangedFolders) -> bool {
        let path = match self {
            Self::File { stamp, .. } | Self::Archive { stamp, .. } | Self::Packed { stamp, .. } => {
                &stamp.path
            }
            Self::Folder { path, .. } if changed.touched(path) => return true,
            // (A folder's own place only matters inside an archive, which goes as a whole.)
            Self::Folder { path, .. } if !archives::is_packed(path) => return false,
            Self::Folder { path, .. } => path,
        };
        let packed_in = archives::split(path).map(|at| at.archive);
        let file = packed_in.as_deref().unwrap_or(path);
        file.parent().is_some_and(|folder| changed.touched(folder))
    }
}

/// A preview, ready to draw.
pub enum Preview {
    /// Text, coloured if it's code.
    Text(Arc<TextPreview>),
    /// Markdown, to show formatted.
    Markdown { source: SharedString, cut: bool },
    /// A picture (an SVG drawn).
    Picture(Arc<RenderImage>),
    /// What's in a folder.
    Folder(FolderSummary),
    /// What's in an archive.
    Archive(Arc<Outline>),
    /// A packed file only Windows can show: it was taken out, so preview that copy instead.
    TakenOut(Arc<Look>),
    /// It's locked with a password.
    Locked,
    /// It's in an archive whose password was typed, and would have to be taken out to be shown.
    KeptLocked,
    /// It takes too long to unpack.
    TooLong,
    /// Windows' own previewer shows it (PDF, Office…), live: the previewer's class id.
    Handler(SharedString),
    /// Windows' previewer would show it, but it came from the internet and isn't unblocked.
    Downloaded,
    /// The file isn't text (and has no other preview here).
    NotText,
    /// The file's contents aren't on this computer (online-only), so it wasn't read.
    NotHere,
    /// Too big to preview.
    TooBig,
    /// It couldn't be read.
    Failed(FsError),
}

/// Text split into lines, with each line's coloured stretches.
pub struct TextPreview {
    /// The lines (none for an empty file).
    pub lines: Arc<[SharedString]>,
    /// Each line's coloured stretches; fewer than the lines when colouring ran out of time.
    pub spans: Arc<[Vec<Span>]>,
    /// The language it's coloured as ("Rust"), if any.
    pub language: Option<&'static str>,
    /// Whether this is only the start of the file.
    pub cut: bool,
}

/// What's directly inside a folder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FolderSummary {
    /// Folders (and links to folders).
    pub folders: u64,
    /// Everything else.
    pub files: u64,
    /// The files' sizes added up.
    pub file_bytes: u64,
    /// Whether counting stopped at [`reading::FOLDER_COUNT_LIMIT`].
    pub more: bool,
}

/// Colours a Markdown code block (shared across frames, so blocks aren't re-coloured each time).
pub type CodeHighlighter =
    Arc<dyn Fn(&CodeBlock) -> Vec<(Range<usize>, HighlightStyle)> + Send + Sync>;

/// The previews cache.
pub struct Previews {
    local: Option<Worker>,
    network: Option<Worker>,
    archives: Option<Worker>,
    done: HashMap<Subject, Kept>,
    /// Asked for and not back yet.
    asked: HashSet<Subject>,
    /// Asked for (and still in `asked`) before a change touched them: what arrives for these may
    /// be from before the change, so it's dropped and they're asked for again.
    stale: HashSet<Subject>,
    clock: u64,
    /// Pictures let go, whose copies on the graphics card are freed between frames.
    let_go: Vec<Arc<RenderImage>>,
    /// The Markdown code colourer, for the colours it was made with.
    code: Option<(SyntaxColors, CodeHighlighter)>,
    /// Hears about changes Shile makes, to forget what they touched.
    _changes: Subscription,
}

struct Kept {
    preview: Arc<Preview>,
    last_used: u64,
}

struct GlobalPreviews(Entity<Previews>);

impl Global for GlobalPreviews {}

impl Previews {
    /// Creates the cache and its helper threads (idle until asked).
    pub fn init(cx: &mut App) {
        let cache = cx.new(|cx| {
            let (sender, mut receiver) = futures::channel::mpsc::unbounded();
            let start = |name: &str| {
                let sender = sender.clone();
                let deliver: worker::Deliver = Box::new(move |subject, preview| {
                    if sender.unbounded_send((subject, preview)).is_err() {
                        log::debug!("a preview arrived after the cache closed");
                    }
                });
                Worker::start(name, deliver)
                    .inspect_err(|e| log::error!("preview thread {name} didn't start: {e}"))
                    .ok()
            };
            let (local, network) = (start("previews"), start("previews-network"));
            let archives = start("previews-archives");
            cx.spawn(async move |this, cx| {
                while let Some(first) = receiver.next().await {
                    let mut arrived = vec![first];
                    while let Ok(more) = receiver.try_recv() {
                        arrived.push(more);
                    }
                    let updated = this.update(cx, |cache: &mut Previews, cx| {
                        for (subject, preview) in arrived {
                            cache.keep(subject, preview);
                        }
                        for image in cache.let_go.drain(..) {
                            cx.drop_image(image, None);
                        }
                        cx.notify();
                    });
                    if updated.is_err() {
                        break;
                    }
                }
            })
            .detach();
            let changes =
                crate::file_ops::observe_changes(cx, |cache: &mut Previews, changed, cx| {
                    cache.forget_touched(changed, cx);
                });
            Previews {
                local,
                network,
                archives,
                done: HashMap::new(),
                asked: HashSet::new(),
                stale: HashSet::new(),
                clock: 0,
                let_go: Vec::new(),
                code: None,
                _changes: changes,
            }
        });
        cx.set_global(GlobalPreviews(cache));
    }

    /// The app-wide cache.
    pub fn global(cx: &App) -> Entity<Self> {
        cx.global::<GlobalPreviews>().0.clone()
    }

    /// Lets every preview go: there's no window to show them in.
    pub fn let_go(cx: &mut App) {
        Self::global(cx).update(cx, |cache, cx| {
            let pictures = cache.done.drain().filter_map(|(_, kept)| {
                let Preview::Picture(image) = &*kept.preview else {
                    return None;
                };
                Some(image.clone())
            });
            cache.let_go.extend(pictures);
            cache.done.shrink_to_fit();
            for image in cache.let_go.drain(..) {
                cx.drop_image(image, None);
            }
        });
    }

    /// The preview of `subject` if it's ready; otherwise it's asked for (once) and `None` means
    /// "still being made". `network` says whether it's across the network.
    pub fn get(&mut self, subject: &Subject, network: bool) -> Option<Arc<Preview>> {
        self.clock += 1;
        if let Some(kept) = self.done.get_mut(subject) {
            kept.last_used = self.clock;
            return Some(kept.preview.clone());
        }
        if self.asked.insert(subject.clone()) {
            let worker = if network {
                &self.network
            } else if subject.needs_archive() {
                &self.archives
            } else {
                &self.local
            };
            match worker {
                Some(worker) => {
                    if let Some(pushed_out) = worker.ask(subject.clone()) {
                        self.asked.remove(&pushed_out);
                        self.stale.remove(&pushed_out);
                    }
                }
                None => {
                    self.asked.remove(subject);
                }
            }
        }
        None
    }

    /// Forgets the previews of files in the folders `changed` touched, and those folders' own
    /// summaries, so they're made again from the disk as it is now.
    fn forget_touched(
        &mut self,
        changed: &crate::file_ops::ChangedFolders,
        cx: &mut Context<Self>,
    ) {
        let touched = |subject: &Subject| subject.touched_by(changed);
        let before = self.done.len();
        let mut let_go = Vec::new();
        self.done.retain(|subject, kept| {
            let keep = !touched(subject);
            if !keep && let Preview::Picture(image) = &*kept.preview {
                let_go.push(image.clone());
            }
            keep
        });
        // Any still being made may arrive from before the change: dropped when it does, then
        // asked for again.
        let in_flight: Vec<Subject> = self.asked.iter().filter(|s| touched(s)).cloned().collect();
        self.stale.extend(in_flight);
        self.let_go.extend(let_go);
        if self.done.len() != before {
            cx.notify();
        }
    }

    /// Keeps a preview that arrived, letting the least recently used go past [`KEEP`].
    fn keep(&mut self, subject: Subject, preview: Preview) {
        self.asked.remove(&subject);
        if self.stale.remove(&subject) {
            // No longer asked: the next look asks for it again, after the change.
            if let Preview::Picture(image) = preview {
                self.let_go.push(image);
            }
            return;
        }
        self.clock += 1;
        self.done.insert(
            subject,
            Kept {
                preview: Arc::new(preview),
                last_used: self.clock,
            },
        );
        while self.done.len() > KEEP {
            let Some(oldest) = self
                .done
                .iter()
                .min_by_key(|(_, kept)| kept.last_used)
                .map(|(subject, _)| subject.clone())
            else {
                break;
            };
            if let Some(kept) = self.done.remove(&oldest)
                && let Preview::Picture(image) = &*kept.preview
            {
                self.let_go.push(image.clone());
            }
        }
    }

    /// The colourer for code blocks in Markdown previews, in `colors`.
    pub fn code_highlighter(&mut self, colors: SyntaxColors) -> CodeHighlighter {
        if let Some((made_for, highlighter)) = &self.code
            && *made_for == colors
        {
            return highlighter.clone();
        }
        let highlighter: CodeHighlighter = Arc::new(move |block: &CodeBlock| {
            // The fence's first word names the language ("rust,ignore", "js title=x").
            let Some(language) = block.lang().and_then(|name| {
                let first = name.split([',', ' ', '{']).next().unwrap_or_default();
                Language::for_fence(first)
            }) else {
                return Vec::new();
            };
            highlight::highlight_block(language, &block.code(), Budget::CODE_BLOCK)
                .into_iter()
                .map(|span| {
                    let style = HighlightStyle {
                        color: Some(token_colour(&colors, span.token)),
                        ..HighlightStyle::default()
                    };
                    (span.range, style)
                })
                .collect()
        });
        self.code = Some((colors, highlighter.clone()));
        highlighter
    }
}

/// The colour of a kind of code.
pub fn token_colour(colors: &SyntaxColors, token: Token) -> Hsla {
    match token {
        Token::Comment => colors.comment,
        Token::Keyword => colors.keyword,
        Token::String => colors.string,
        Token::Number => colors.number,
        Token::Constant => colors.constant,
        Token::Function => colors.function,
        Token::Type => colors.type_name,
        Token::Tag => colors.tag,
        Token::Attribute => colors.attribute,
        Token::Inserted => colors.inserted,
        Token::Deleted => colors.deleted,
    }
}

/// Calls `on_change` on a view whenever new previews may have arrived.
pub fn observe<V: 'static>(
    cx: &mut Context<V>,
    mut on_change: impl FnMut(&mut V, &mut Context<V>) + 'static,
) -> gpui::Subscription {
    cx.observe(&Previews::global(cx), move |view, _, cx| {
        on_change(view, cx)
    })
}
