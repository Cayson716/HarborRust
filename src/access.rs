//! Tells screen readers (and Harbor's own tests) what is on each window: every control by name, with a way to press it.
use crate::{core::on_main, ui::Region};
use std::{collections::HashMap, sync::Mutex};
use windows::{Win32::{Foundation::*, System::{Com::SAFEARRAY, Ole::*, Variant::*}, UI::{Accessibility::*, WindowsAndMessaging::OBJID_CLIENT}}, core::*};

type List = (Vec<Region>, (f32, f32), f32); static ALL: Mutex<Option<HashMap<isize, List>>> = Mutex::new(None);
pub fn update(h: HWND, r: &[Region], org: (f32, f32), k: f32) { ALL.lock().unwrap().get_or_insert_with(HashMap::new).insert(h.0 as isize, (r.to_vec(), org, k)); }
pub fn root(h: HWND, w: WPARAM, l: LPARAM) -> LRESULT { unsafe { if l.0 as i32 == UiaRootObjectId || l.0 as i32 == OBJID_CLIENT.0 && false { let p: IRawElementProviderSimple = Node { h: h.0 as isize, at: None }.into(); return UiaReturnRawElementProvider(h, w, l, &p); } windows::Win32::UI::WindowsAndMessaging::DefWindowProcW(h, windows::Win32::UI::WindowsAndMessaging::WM_GETOBJECT, w, l) } }
fn list(h: isize) -> Option<List> { ALL.lock().unwrap().as_ref()?.get(&h).cloned() }

#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IRawElementProviderFragmentRoot, IInvokeProvider, IToggleProvider)]
struct Node { h: isize, at: Option<u64> }
impl Node { fn me(&self) -> Option<(Region, usize, List)> { let l = list(self.h)?; let k = self.at?; let i = l.0.iter().position(|r| r.id == k)?; Some((l.0[i].clone(), i, l)) } fn near(&self, i: Option<usize>) -> Result<IRawElementProviderFragment> { let l = list(self.h).ok_or(Error::empty())?; let r = i.and_then(|i| l.0.get(i)).ok_or(Error::empty())?; Ok(Node { h: self.h, at: Some(r.id) }.into()) } }
impl IRawElementProviderSimple_Impl for Node_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> { Ok(ProviderOptions_ServerSideProvider) }
    fn GetPatternProvider(&self, id: UIA_PATTERN_ID) -> Result<IUnknown> { let Some((r, ..)) = self.me() else { return Err(Error::empty()) }; if id == UIA_InvokePatternId || id == UIA_TogglePatternId && r.on.is_some() { return Ok(self.to_interface()); } Err(Error::empty()) }
    fn GetPropertyValue(&self, id: UIA_PROPERTY_ID) -> Result<VARIANT> { let Some((r, ..)) = self.me() else { return Ok(VARIANT::default()) }; Ok(match id { UIA_NamePropertyId => VARIANT::from(BSTR::from(r.name.as_str())), UIA_ControlTypePropertyId => VARIANT::from(UIA_ButtonControlTypeId.0 as i32), UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId | UIA_IsEnabledPropertyId => VARIANT::from(true), _ => VARIANT::default() }) }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> { if self.at.is_some() { return Err(Error::empty()); } unsafe { UiaHostProviderFromHwnd(HWND(self.h as _)) } }
}
impl IRawElementProviderFragment_Impl for Node_Impl {
    fn Navigate(&self, d: NavigateDirection) -> Result<IRawElementProviderFragment> { match (self.at, d) { (None, NavigateDirection_FirstChild) => self.near(Some(0)), (None, NavigateDirection_LastChild) => { let n = list(self.h).map_or(0, |l| l.0.len()); self.near(n.checked_sub(1)) } (Some(_), NavigateDirection_Parent) => Ok(Node { h: self.h, at: None }.into()), (Some(_), NavigateDirection_NextSibling) => self.near(self.me().map(|m| m.1 + 1)), (Some(_), NavigateDirection_PreviousSibling) => self.near(self.me().and_then(|m| m.1.checked_sub(1))), _ => Err(Error::empty()) } }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> { let Some(k) = self.at else { return Ok(std::ptr::null_mut()) }; unsafe { let a = SafeArrayCreateVector(VT_I4, 0, 3); for (i, v) in [UiaAppendRuntimeId as i32, k as i32, (k >> 32) as i32].iter().enumerate() { SafeArrayPutElement(a, &(i as i32), v as *const _ as _)?; } Ok(a) } }
    fn BoundingRectangle(&self) -> Result<UiaRect> { let Some((r, _, l)) = self.me() else { return Ok(UiaRect::default()) }; let k = l.2; Ok(UiaRect { left: (l.1.0 + r.rect.x * k) as f64, top: (l.1.1 + r.rect.y * k) as f64, width: (r.rect.w * k) as f64, height: (r.rect.h * k) as f64 }) }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> { Ok(std::ptr::null_mut()) } fn SetFocus(&self) -> Result<()> { Ok(()) }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> { Ok(Node { h: self.h, at: None }.into()) }
}
impl IRawElementProviderFragmentRoot_Impl for Node_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> { let l = list(self.h).ok_or(Error::empty())?; let p = ((x as f32 - l.1.0) / l.2, (y as f32 - l.1.1) / l.2); self.near(l.0.iter().rposition(|r| r.rect.has(p))) }
    fn GetFocus(&self) -> Result<IRawElementProviderFragment> { Err(Error::empty()) }
}
impl IInvokeProvider_Impl for Node_Impl { fn Invoke(&self) -> Result<()> { if let Some(k) = self.at { let h = self.h; on_main(move |c| c.push(h, k)); } Ok(()) } }
impl IToggleProvider_Impl for Node_Impl { fn Toggle(&self) -> Result<()> { self.Invoke() } fn ToggleState(&self) -> Result<ToggleState> { Ok(if self.me().is_some_and(|m| m.0.on == Some(true)) { ToggleState_On } else { ToggleState_Off }) } }
