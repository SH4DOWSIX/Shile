//! Receiving files dragged onto a Shile window (Phase 3 task 9), from Explorer, other programs,
//! another Shile window or Shile itself: Windows' OLE drag and drop.
//!
//! [`install`] replaces GPUI's own receiver on a window (which always answers "copy" and ignores
//! the keys and the right button) with one that asks a [`DropHandler`] what each spot would do.
//! This module does the Windows side:
//!
//! - reads the list of files the drag carries (`CF_HDROP`), exactly, once as it comes in; a drag
//!   carrying nothing a folder can take (text from a web page, say) is refused;
//! - passes awkward drags (items only handed over for the drop, virtual files, shell items) to
//!   the folder's own Windows drop handler when the app says so ([`crate::windows_drop`]);
//! - passes on the keys held and whether it's a right-button drag (remembered from the start: on
//!   drop the button is already up);
//! - answers Windows with the handler's effect, which sets the pointer (move, copy, shortcut,
//!   "no");
//! - shows the drag's picture (the source's, through Windows' drag helper) and Explorer's caption
//!   under it ("Move to Documents"), where the source allows captions.
//!
//! Everything here runs on the window's (UI) thread, inside Windows' drag loop, so the handler
//! must answer at once and must not wait on anything. Reading the file list asks the source
//! program for it, which Windows does across processes; Explorer answers straight away.

use std::cell::RefCell;
use std::path::PathBuf;

use shile_core::drop_effect::{Effect, Effects, Keys};
use windows::Win32::Foundation::{GlobalFree, HWND, POINT, POINTL, S_OK};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM,
    STGMEDIUM_0, TYMED_HGLOBAL,
};
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock};
use windows::Win32::System::Ole::{
    CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, DROPEFFECT_NONE,
    IDropTarget, IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
};
use windows::Win32::System::SystemServices::{
    MK_CONTROL, MK_RBUTTON, MK_SHIFT, MODIFIERKEYS_FLAGS,
};
use windows::Win32::UI::Shell::{
    CFSTR_DROPDESCRIPTION, CLSID_DragDropHelper, DROPDESCRIPTION, DROPIMAGE_COPY,
    DROPIMAGE_INVALID, DROPIMAGE_LINK, DROPIMAGE_MOVE, DROPIMAGE_NONE, DROPIMAGETYPE, HDROP,
    IDropTargetHelper,
};
use windows::core::{Ref, implement};

use crate::hdrop;

use crate::window_frame::WindowId;

/// The Alt key in a drag's key state (`MK_ALT`, which the `windows` crate leaves out).
const MK_ALT: u32 = 0x20;

/// A point in a window's client area, in physical pixels (divide by the window's scale for
/// GPUI's logical pixels).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientPoint {
    pub x: i32,
    pub y: i32,
}

/// The caption Windows draws under the dragged picture, Explorer style: `message` with `%1`
/// standing for `place`, which is drawn highlighted ("Move to %1", "Documents").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Caption {
    pub message: String,
    pub place: String,
}

/// What a drag carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Carried {
    /// Plain files and folders, which Shile copies, moves or links to itself.
    Files(Vec<PathBuf>),
    /// Something only Windows' own drop handler for a folder can take ([`crate::windows_drop`]):
    /// a drop of it is passed on ([`Dropped::PassOn`]). With the files handed over, if it has
    /// a file list (none for virtual files and shell items).
    ForWindows(Vec<PathBuf>),
}

/// What became of a drop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dropped {
    /// Shile took it: the effect to report to the source (see [`DropHandler::dropped`]).
    Done(Effect),
    /// Pass it to the Windows drop handler of this folder, as Explorer would take it.
    PassOn(PathBuf),
}

/// What a spot would do with the drag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub effect: Effect,
    /// Shown only while the effect isn't [`Effect::None`].
    pub caption: Option<Caption>,
}

impl Answer {
    /// The drag can't be dropped here.
    pub const REFUSED: Self = Self {
        effect: Effect::None,
        caption: None,
    };
}

/// What the app answers while files are dragged over one of its windows. Called on the UI
/// thread, inside Windows' drag loop: answer at once.
pub trait DropHandler {
    /// A drag came in, carrying `carried` (`None`: nothing a folder can take, and every spot
    /// refuses it).
    fn enter(
        &self,
        carried: Option<Carried>,
        at: ClientPoint,
        keys: Keys,
        allowed: Effects,
    ) -> Answer;
    /// It moved (or keys changed, or Windows asks again while it rests).
    fn over(&self, at: ClientPoint, keys: Keys, allowed: Effects) -> Answer;
    /// It left the window, or was cancelled (Escape).
    fn leave(&self);
    /// It was dropped. Answers what became of it; for one Shile takes, the effect to report to
    /// the source: **a move is reported as [`Effect::None`]**, because Shile does the move itself
    /// (later, after any question), and a source told "moved" may delete its items.
    fn dropped(&self, at: ClientPoint, keys: Keys, allowed: Effects) -> Dropped;
}

/// Shile's receiver on a window; taken off again when dropped.
pub struct Registration {
    hwnd: HWND,
}

impl Drop for Registration {
    fn drop(&mut self) {
        // SAFETY: plain call; failing (the window already destroyed) is harmless.
        if let Err(e) = unsafe { RevokeDragDrop(self.hwnd) } {
            log::debug!("drop target already gone: {e}");
        }
    }
}

/// Makes `handler` answer every drag onto `window`, in place of GPUI's receiver. Must be called
/// on the window's thread (where OLE is set up), after GPUI has registered its own.
pub fn install(window: WindowId, handler: Box<dyn DropHandler>) -> Result<Registration, String> {
    let hwnd = HWND(window.0 as *mut core::ffi::c_void);
    // SAFETY: plain COM creation on an OLE thread; without the helper, drags just show no
    // picture.
    let helper: Option<IDropTargetHelper> =
        unsafe { CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER) }
            .inspect_err(|e| log::warn!("no drag picture helper: {e}"))
            .ok();
    let target: IDropTarget = Target {
        hwnd,
        handler,
        helper,
        session: RefCell::new(None),
    }
    .into();
    // SAFETY: `hwnd` is a live window on this thread. GPUI's receiver goes first (Windows keeps
    // one per window); if it wasn't there, revoking just fails.
    unsafe {
        if let Err(e) = RevokeDragDrop(hwnd) {
            log::debug!("no drop target to replace: {e}");
        }
        RegisterDragDrop(hwnd, &target).map_err(|e| e.message())?;
    }
    Ok(Registration { hwnd })
}

/// One drag over the window, from entering to leaving or dropping.
struct Session {
    data: IDataObject,
    /// It started with the right button down.
    right_button: bool,
    /// The keys and buttons last held while dragging (for Windows' own drop handler).
    held: MODIFIERKEYS_FLAGS,
    /// The caption last set on the drag (`None`: Windows' own, none).
    caption: Option<(DROPIMAGETYPE, Caption)>,
}

#[implement(IDropTarget)]
struct Target {
    hwnd: HWND,
    handler: Box<dyn DropHandler>,
    helper: Option<IDropTargetHelper>,
    session: RefCell<Option<Session>>,
}

#[allow(non_snake_case)] // Windows' names
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        key_state: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let data = data.ok()?;
        // SAFETY: Windows passes a valid pointer to the allowed effects, written back below.
        let allowed = effects_from(unsafe { *effect });
        let carried = crate::windows_drop::carried(data, files_in(data));
        let keys = keys_from(key_state, key_state.0 & MK_RBUTTON.0 != 0);
        *self.session.borrow_mut() = Some(Session {
            data: data.clone(),
            right_button: keys.right_button,
            held: key_state,
            caption: None,
        });
        let answer = self.handler.enter(carried, self.client(pt), keys, allowed);
        let chosen = self.show(&answer);
        // SAFETY: as above.
        unsafe { *effect = chosen };
        if let Some(helper) = &self.helper {
            let screen = POINT { x: pt.x, y: pt.y };
            // SAFETY: live window, data object and point for the call.
            if let Err(e) = unsafe { helper.DragEnter(self.hwnd, data, &raw const screen, chosen) }
            {
                log::debug!("drag picture: {e}");
            }
        }
        Ok(())
    }

    fn DragOver(
        &self,
        key_state: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        // SAFETY: Windows passes a valid pointer to the allowed effects, written back below.
        let allowed = effects_from(unsafe { *effect });
        let right = self.right_button();
        if let Some(session) = self.session.borrow_mut().as_mut() {
            session.held = key_state;
        }
        let answer = self
            .handler
            .over(self.client(pt), keys_from(key_state, right), allowed);
        let chosen = self.show(&answer);
        // SAFETY: as above.
        unsafe { *effect = chosen };
        if let Some(helper) = &self.helper {
            let screen = POINT { x: pt.x, y: pt.y };
            // SAFETY: a point for the call.
            if let Err(e) = unsafe { helper.DragOver(&raw const screen, chosen) } {
                log::debug!("drag picture: {e}");
            }
        }
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        self.handler.leave();
        if let Some(session) = self.session.borrow_mut().take()
            && session.caption.is_some()
        {
            // Hand the caption back to the source (or the next window).
            set_caption(&session.data, DROPIMAGE_INVALID, "", "");
        }
        if let Some(helper) = &self.helper {
            // SAFETY: plain call.
            if let Err(e) = unsafe { helper.DragLeave() } {
                log::debug!("drag picture: {e}");
            }
        }
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        key_state: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        // SAFETY: Windows passes a valid pointer to the allowed effects, written back below.
        let offered = unsafe { *effect };
        let allowed = effects_from(offered);
        let right = self.right_button();
        let session = self.session.borrow_mut().take();
        let dropped = self
            .handler
            .dropped(self.client(pt), keys_from(key_state, right), allowed);
        let held = session.as_ref().map_or(key_state, |s| s.held);
        if let Some(session) = session
            && session.caption.is_some()
        {
            set_caption(&session.data, DROPIMAGE_INVALID, "", "");
        }
        let reported = match &dropped {
            Dropped::Done(done) => to_drop_effect(*done),
            Dropped::PassOn(_) => DROPEFFECT_NONE,
        };
        // Shile's picture goes first: Windows' handler may show a menu or a question.
        self.drop_picture(data.ok().ok(), pt, reported);
        let reported = match (dropped, data.ok()) {
            (Dropped::PassOn(folder), Ok(data)) => {
                crate::windows_drop::pass_on(data, &folder, held, key_state, *pt, offered)
            }
            _ => reported,
        };
        // SAFETY: as above.
        unsafe { *effect = reported };
        Ok(())
    }
}

impl Target_Impl {
    /// Ends the drag picture at `pt` (screen pixels), the drop having done `reported`.
    fn drop_picture(&self, data: Option<&IDataObject>, pt: &POINTL, reported: DROPEFFECT) {
        if let (Some(helper), Some(data)) = (&self.helper, data) {
            let screen = POINT { x: pt.x, y: pt.y };
            // SAFETY: live data object and point for the call.
            let shown =
                unsafe { IDropTargetHelper::Drop(helper, data, &raw const screen, reported) };
            if let Err(e) = shown {
                log::debug!("drag picture: {e}");
            }
        }
    }

    /// `pt` (screen pixels) in the window's client area.
    fn client(&self, pt: &POINTL) -> ClientPoint {
        let mut point = POINT { x: pt.x, y: pt.y };
        // SAFETY: live window, a point to convert in place.
        if !unsafe { ScreenToClient(self.hwnd, &raw mut point) }.as_bool() {
            log::debug!("could not place a drag point in the window");
        }
        ClientPoint {
            x: point.x,
            y: point.y,
        }
    }

    /// Whether the drag under way is a right-button one.
    fn right_button(&self) -> bool {
        self.session
            .borrow()
            .as_ref()
            .is_some_and(|s| s.right_button)
    }

    /// Puts the answer's caption on the drag (when it changed); the effect to answer Windows.
    fn show(&self, answer: &Answer) -> DROPEFFECT {
        let effect = to_drop_effect(answer.effect);
        let wanted = match (&answer.caption, answer.effect) {
            (_, Effect::None) | (None, _) => None,
            (Some(caption), effect) => Some((image_type(effect), caption.clone())),
        };
        let mut session = self.session.borrow_mut();
        if let Some(session) = session.as_mut()
            && session.caption != wanted
        {
            match &wanted {
                Some((kind, caption)) => {
                    set_caption(&session.data, *kind, &caption.message, &caption.place);
                }
                // A refusal shows the "no" pointer with no words.
                None => set_caption(&session.data, DROPIMAGE_NONE, "", ""),
            }
            session.caption = wanted;
        }
        effect
    }
}

/// The files a drag carries, or `None` if it carries none.
fn files_in(data: &IDataObject) -> Option<Vec<PathBuf>> {
    let format = format_of(CF_HDROP.0);
    // SAFETY: plain queries on a live data object; the medium is released after reading, and
    // the list is read while the medium is held.
    unsafe {
        if data.QueryGetData(&raw const format) != S_OK {
            return None;
        }
        let mut medium = data
            .GetData(&raw const format)
            .inspect_err(|e| log::debug!("a drag's file list couldn't be read: {e}"))
            .ok()?;
        // Windows reads the list from the handle itself (as from the clipboard's).
        let paths = if medium.u.hGlobal.is_invalid() {
            Vec::new()
        } else {
            hdrop::decode(HDROP(medium.u.hGlobal.0))
        };
        ReleaseStgMedium(&raw mut medium);
        (!paths.is_empty()).then_some(paths)
    }
}

/// Unlocks global memory locked once (Windows reports "failure" with no error when the lock
/// count reaches zero, which is expected).
fn unlock(memory: windows::Win32::Foundation::HGLOBAL) {
    // SAFETY: `memory` was locked by the caller.
    if let Err(e) = unsafe { windows::Win32::System::Memory::GlobalUnlock(memory) }
        && e.code().is_err()
    {
        log::debug!("could not unlock drag data: {e}");
    }
}

/// A request for `format` as global memory.
pub(crate) fn format_of(format: u16) -> FORMATETC {
    FORMATETC {
        cfFormat: format,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

/// Sets the drag's caption (`DROPIMAGE_INVALID`: hands it back to the source). Windows draws
/// it only for sources that allow captions; failing just leaves none.
fn set_caption(data: &IDataObject, kind: DROPIMAGETYPE, message: &str, place: &str) {
    // (Filled apart: the description is a packed struct, so its fields can't be borrowed.)
    let mut text = [0u16; 260];
    let mut insert = [0u16; 260];
    fill(&mut text, message);
    fill(&mut insert, place);
    let description = DROPDESCRIPTION {
        r#type: kind,
        szMessage: text,
        szInsert: insert,
    };
    // SAFETY: a registered format name; global memory sized for the description, written while
    // locked; handed to the data object (which frees it) or freed here if refused.
    unsafe {
        let format = RegisterClipboardFormatW(CFSTR_DROPDESCRIPTION);
        let Ok(format) = u16::try_from(format) else {
            return;
        };
        let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of::<DROPDESCRIPTION>()) else {
            return;
        };
        let target = GlobalLock(memory).cast::<DROPDESCRIPTION>();
        if target.is_null() {
            if let Err(e) = GlobalFree(Some(memory)) {
                log::debug!("could not free a caption: {e}");
            }
            return;
        }
        target.write(description);
        unlock(memory);
        let medium = STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: STGMEDIUM_0 { hGlobal: memory },
            pUnkForRelease: std::mem::ManuallyDrop::new(None),
        };
        let format = format_of(format);
        if data
            .SetData(&raw const format, &raw const medium, true)
            .is_err()
            && let Err(e) = GlobalFree(Some(memory))
        {
            log::debug!("could not free a refused caption: {e}");
        }
    }
}

/// Copies `text` into a fixed, nul-terminated UTF-16 field, cut short if it doesn't fit.
fn fill(field: &mut [u16], text: &str) {
    let room = field.len().saturating_sub(1);
    for (slot, unit) in field.iter_mut().zip(text.encode_utf16().take(room)) {
        *slot = unit;
    }
}

pub(crate) fn effects_from(effect: DROPEFFECT) -> Effects {
    Effects {
        copy: effect.0 & DROPEFFECT_COPY.0 != 0,
        moving: effect.0 & DROPEFFECT_MOVE.0 != 0,
        link: effect.0 & DROPEFFECT_LINK.0 != 0,
    }
}

/// `effects` as Windows writes them (for a drag Shile starts).
pub(crate) fn to_drop_effects(effects: Effects) -> DROPEFFECT {
    [Effect::Copy, Effect::Move, Effect::Link]
        .into_iter()
        .filter(|e| effects.allows(*e))
        .fold(DROPEFFECT_NONE, |all, e| {
            DROPEFFECT(all.0 | to_drop_effect(e).0)
        })
}

fn to_drop_effect(effect: Effect) -> DROPEFFECT {
    match effect {
        Effect::None => DROPEFFECT_NONE,
        Effect::Copy => DROPEFFECT_COPY,
        Effect::Move => DROPEFFECT_MOVE,
        Effect::Link => DROPEFFECT_LINK,
    }
}

fn image_type(effect: Effect) -> DROPIMAGETYPE {
    match effect {
        Effect::None => DROPIMAGE_NONE,
        Effect::Copy => DROPIMAGE_COPY,
        Effect::Move => DROPIMAGE_MOVE,
        Effect::Link => DROPIMAGE_LINK,
    }
}

fn keys_from(state: MODIFIERKEYS_FLAGS, right_button: bool) -> Keys {
    Keys {
        ctrl: state.0 & MK_CONTROL.0 != 0,
        shift: state.0 & MK_SHIFT.0 != 0,
        alt: state.0 & MK_ALT != 0,
        right_button,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_effects_are_read_from_windows_flags() {
        let keys = keys_from(MODIFIERKEYS_FLAGS(MK_CONTROL.0 | MK_SHIFT.0), false);
        assert!(keys.ctrl && keys.shift && !keys.alt && !keys.right_button);
        assert!(keys_from(MODIFIERKEYS_FLAGS(MK_ALT), true).alt);
        let all = effects_from(DROPEFFECT(
            DROPEFFECT_COPY.0 | DROPEFFECT_MOVE.0 | DROPEFFECT_LINK.0,
        ));
        assert_eq!(all, Effects::ALL);
        assert_eq!(effects_from(DROPEFFECT_NONE), Effects::default());
        for effects in [Effects::ALL, Effects::LINK_ONLY, Effects::default()] {
            assert_eq!(effects_from(to_drop_effects(effects)), effects);
        }
        for effect in [Effect::None, Effect::Copy, Effect::Move, Effect::Link] {
            let back = effects_from(to_drop_effect(effect));
            assert_eq!(back.allows(effect), effect != Effect::None);
        }
    }

    #[test]
    fn captions_are_cut_to_fit_and_end_in_a_nul() {
        let mut field = [0u16; 5];
        fill(&mut field, "abcdefgh");
        assert_eq!(field, [97, 98, 99, 100, 0]);
        let mut field = [0u16; 5];
        fill(&mut field, "ab");
        assert_eq!(field, [97, 98, 0, 0, 0]);
    }
}
