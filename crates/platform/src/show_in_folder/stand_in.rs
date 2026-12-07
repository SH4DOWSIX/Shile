//! What stands in for a folder's window when another app asks one to select an item
//! ([`super`]): the window, its browser and its view in one object. It hears which item is meant;
//! everything else an app could ask a folder window for is "not here".

use std::cell::RefCell;
use std::ffi::c_void;
use std::rc::Rc;

use windows::Win32::Foundation::{
    E_NOTIMPL, HWND, LPARAM, LRESULT, RECT, S_FALSE, SHANDLE_PTR, VARIANT_BOOL, WPARAM,
};
use windows::Win32::System::Com::{
    CoTaskMemFree, DISPATCH_FLAGS, DISPPARAMS, EXCEPINFO, IDispatch, IDispatch_Impl,
    IServiceProvider, IServiceProvider_Impl, IStream, ITypeInfo,
};
use windows::Win32::System::Ole::{IOleWindow_Impl, OLEMENUGROUPWIDTHS};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Controls::{LPFNSVADDPROPSHEETPAGE, TBBUTTON};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    _SVGIO, FOLDERSETTINGS, IShellBrowser, IShellBrowser_Impl, IShellItem, IShellView,
    IShellView_Impl, IWebBrowser_Impl, IWebBrowserApp, IWebBrowserApp_Impl, SHCreateItemWithParent,
    SIGDN_PARENTRELATIVEPARSING, SVSI_SELECT,
};
use windows::Win32::UI::WindowsAndMessaging::{HMENU, MSG};
use windows::core::{
    BOOL, BSTR, GUID, HRESULT, IUnknown, IUnknownImpl as _, Interface as _, PCWSTR, Ref, Result,
    implement,
};

use crate::drag_source::ItemIds;

/// Stands in for the folder's window, its browser and its view, all in one.
#[implement(IWebBrowserApp, IServiceProvider, IShellBrowser, IShellView)]
pub(super) struct StandIn {
    pub folder: ItemIds,
    /// The window reported for it.
    pub hidden: HWND,
    /// The item to select, once told.
    pub name: Rc<RefCell<Option<String>>>,
}

fn not_here<T>() -> Result<T> {
    Err(E_NOTIMPL.into())
}

impl IServiceProvider_Impl for StandIn_Impl {
    fn QueryService(
        &self,
        _service: *const GUID,
        wanted: *const GUID,
        found: *mut *mut c_void,
    ) -> Result<()> {
        let me: IUnknown = self.to_interface();
        // SAFETY: the caller's pointers, passed on as they are.
        unsafe { me.query(wanted, found) }.ok()
    }
}

impl IShellView_Impl for StandIn_Impl {
    fn SelectItem(&self, item: *const ITEMIDLIST, flags: u32) -> Result<()> {
        let selects = flags & SVSI_SELECT.0.unsigned_abs() != 0;
        if item.is_null() || !selects || self.name.borrow().is_some() {
            return Ok(());
        }
        let folder = self.folder.pointers().first().copied();
        // SAFETY: the folder's id is this object's; the item's, below that folder, is the
        // caller's for this call. The name is copied and then given back to Windows.
        let name = unsafe {
            let item: IShellItem = SHCreateItemWithParent(folder, None, item)?;
            let name = item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING)?;
            let copy = name.to_string();
            CoTaskMemFree(Some(name.0.cast()));
            copy?
        };
        // One item in that folder, nothing that leads elsewhere.
        if !name.is_empty() && !name.contains(['\\', '/', ':']) {
            *self.name.borrow_mut() = Some(name);
        }
        Ok(())
    }

    fn TranslateAccelerator(&self, _: *const MSG) -> HRESULT {
        S_FALSE
    }
    fn EnableModeless(&self, _: BOOL) -> Result<()> {
        Ok(())
    }
    fn UIActivate(&self, _: u32) -> Result<()> {
        Ok(())
    }
    fn Refresh(&self) -> Result<()> {
        Ok(())
    }
    fn CreateViewWindow(
        &self,
        _: Ref<IShellView>,
        _: *const FOLDERSETTINGS,
        _: Ref<IShellBrowser>,
        _: *const RECT,
    ) -> Result<HWND> {
        not_here()
    }
    fn DestroyViewWindow(&self) -> Result<()> {
        not_here()
    }
    fn GetCurrentInfo(&self) -> Result<FOLDERSETTINGS> {
        not_here()
    }
    fn AddPropertySheetPages(&self, _: u32, _: LPFNSVADDPROPSHEETPAGE, _: LPARAM) -> Result<()> {
        not_here()
    }
    fn SaveViewState(&self) -> Result<()> {
        not_here()
    }
    fn GetItemObject(&self, _: &_SVGIO, _: *const GUID, _: *mut *mut c_void) -> Result<()> {
        not_here()
    }
}

impl IShellBrowser_Impl for StandIn_Impl {
    fn QueryActiveShellView(&self) -> Result<IShellView> {
        Ok(self.to_interface())
    }

    fn InsertMenusSB(&self, _: HMENU, _: *mut OLEMENUGROUPWIDTHS) -> Result<()> {
        not_here()
    }
    fn SetMenuSB(&self, _: HMENU, _: isize, _: HWND) -> Result<()> {
        not_here()
    }
    fn RemoveMenusSB(&self, _: HMENU) -> Result<()> {
        not_here()
    }
    fn SetStatusTextSB(&self, _: &PCWSTR) -> Result<()> {
        not_here()
    }
    fn EnableModelessSB(&self, _: BOOL) -> Result<()> {
        not_here()
    }
    fn TranslateAcceleratorSB(&self, _: *const MSG, _: u16) -> Result<()> {
        not_here()
    }
    fn BrowseObject(&self, _: *const ITEMIDLIST, _: u32) -> Result<()> {
        not_here()
    }
    fn GetViewStateStream(&self, _: u32) -> Result<IStream> {
        not_here()
    }
    fn GetControlWindow(&self, _: u32) -> Result<HWND> {
        not_here()
    }
    fn SendControlMsg(&self, _: u32, _: u32, _: WPARAM, _: LPARAM, _: *mut LRESULT) -> Result<()> {
        not_here()
    }
    fn OnViewWindowActive(&self, _: Ref<IShellView>) -> Result<()> {
        not_here()
    }
    fn SetToolbarItems(&self, _: *const TBBUTTON, _: u32, _: u32) -> Result<()> {
        not_here()
    }
}

impl IOleWindow_Impl for StandIn_Impl {
    fn GetWindow(&self) -> Result<HWND> {
        not_here()
    }
    fn ContextSensitiveHelp(&self, _: BOOL) -> Result<()> {
        not_here()
    }
}

impl IDispatch_Impl for StandIn_Impl {
    fn GetTypeInfoCount(&self) -> Result<u32> {
        Ok(0)
    }
    fn GetTypeInfo(&self, _: u32, _: u32) -> Result<ITypeInfo> {
        not_here()
    }
    fn GetIDsOfNames(
        &self,
        _: *const GUID,
        _: *const PCWSTR,
        _: u32,
        _: u32,
        _: *mut i32,
    ) -> Result<()> {
        not_here()
    }
    fn Invoke(
        &self,
        _: i32,
        _: *const GUID,
        _: u32,
        _: DISPATCH_FLAGS,
        _: *const DISPPARAMS,
        _: *mut VARIANT,
        _: *mut EXCEPINFO,
        _: *mut u32,
    ) -> Result<()> {
        not_here()
    }
}

impl IWebBrowser_Impl for StandIn_Impl {
    fn GoBack(&self) -> Result<()> {
        not_here()
    }
    fn GoForward(&self) -> Result<()> {
        not_here()
    }
    fn GoHome(&self) -> Result<()> {
        not_here()
    }
    fn GoSearch(&self) -> Result<()> {
        not_here()
    }
    fn Navigate(
        &self,
        _: &BSTR,
        _: *const VARIANT,
        _: *const VARIANT,
        _: *const VARIANT,
        _: *const VARIANT,
    ) -> Result<()> {
        not_here()
    }
    fn Refresh(&self) -> Result<()> {
        not_here()
    }
    fn Refresh2(&self, _: *const VARIANT) -> Result<()> {
        not_here()
    }
    fn Stop(&self) -> Result<()> {
        not_here()
    }
    fn Application(&self) -> Result<IDispatch> {
        not_here()
    }
    fn Parent(&self) -> Result<IDispatch> {
        not_here()
    }
    fn Container(&self) -> Result<IDispatch> {
        not_here()
    }
    /// What the window shows: the asking app asks this for the view.
    fn Document(&self) -> Result<IDispatch> {
        let me: IWebBrowserApp = self.to_interface();
        me.cast()
    }
    fn TopLevelContainer(&self) -> Result<VARIANT_BOOL> {
        not_here()
    }
    fn Type(&self) -> Result<BSTR> {
        not_here()
    }
    fn Left(&self) -> Result<i32> {
        not_here()
    }
    fn SetLeft(&self, _: i32) -> Result<()> {
        not_here()
    }
    fn Top(&self) -> Result<i32> {
        not_here()
    }
    fn SetTop(&self, _: i32) -> Result<()> {
        not_here()
    }
    fn Width(&self) -> Result<i32> {
        not_here()
    }
    fn SetWidth(&self, _: i32) -> Result<()> {
        not_here()
    }
    fn Height(&self) -> Result<i32> {
        not_here()
    }
    fn SetHeight(&self, _: i32) -> Result<()> {
        not_here()
    }
    fn LocationName(&self) -> Result<BSTR> {
        not_here()
    }
    fn LocationURL(&self) -> Result<BSTR> {
        not_here()
    }
    fn Busy(&self) -> Result<VARIANT_BOOL> {
        not_here()
    }
}

impl IWebBrowserApp_Impl for StandIn_Impl {
    fn Quit(&self) -> Result<()> {
        not_here()
    }
    fn ClientToWindow(&self, _: *mut i32, _: *mut i32) -> Result<()> {
        not_here()
    }
    fn PutProperty(&self, _: &BSTR, _: &VARIANT) -> Result<()> {
        not_here()
    }
    fn GetProperty(&self, _: &BSTR) -> Result<VARIANT> {
        not_here()
    }
    fn Name(&self) -> Result<BSTR> {
        not_here()
    }
    fn HWND(&self) -> Result<SHANDLE_PTR> {
        Ok(SHANDLE_PTR(self.hidden.0 as isize))
    }
    fn FullName(&self) -> Result<BSTR> {
        not_here()
    }
    fn Path(&self) -> Result<BSTR> {
        not_here()
    }
    fn Visible(&self) -> Result<VARIANT_BOOL> {
        not_here()
    }
    fn SetVisible(&self, _: VARIANT_BOOL) -> Result<()> {
        not_here()
    }
    fn StatusBar(&self) -> Result<VARIANT_BOOL> {
        not_here()
    }
    fn SetStatusBar(&self, _: VARIANT_BOOL) -> Result<()> {
        not_here()
    }
    fn StatusText(&self) -> Result<BSTR> {
        not_here()
    }
    fn SetStatusText(&self, _: &BSTR) -> Result<()> {
        not_here()
    }
    fn ToolBar(&self) -> Result<i32> {
        not_here()
    }
    fn SetToolBar(&self, _: i32) -> Result<()> {
        not_here()
    }
    fn MenuBar(&self) -> Result<VARIANT_BOOL> {
        not_here()
    }
    fn SetMenuBar(&self, _: VARIANT_BOOL) -> Result<()> {
        not_here()
    }
    fn FullScreen(&self) -> Result<VARIANT_BOOL> {
        not_here()
    }
    fn SetFullScreen(&self, _: VARIANT_BOOL) -> Result<()> {
        not_here()
    }
}
