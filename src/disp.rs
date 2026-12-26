//! Talking to older Windows parts that only answer to names: the file index and the list of open folders.
use windows::{Win32::{Foundation::VARIANT_BOOL, System::{Com::*, Variant::*}}, core::*};
pub struct Obj(pub IDispatch);
impl Obj {
    pub fn new(id: PCWSTR) -> Result<Self> { unsafe { let c = CLSIDFromProgID(id)?; Ok(Self(CoCreateInstance(&c, None, CLSCTX_ALL)?)) } }
    fn call(&self, name: &str, flags: DISPATCH_FLAGS, args: &[VARIANT]) -> Result<VARIANT> { unsafe { let n = HSTRING::from(name); let mut id = 0; self.0.GetIDsOfNames(&GUID::zeroed(), &PCWSTR(n.as_ptr()), 1, 0, &mut id)?; let mut a: Vec<VARIANT> = args.iter().rev().cloned().collect(); let p = DISPPARAMS { rgvarg: a.as_mut_ptr() as _, cArgs: a.len() as u32, ..Default::default() }; let mut r = VARIANT::default(); self.0.Invoke(id, &GUID::zeroed(), 0, flags, &p, Some(&mut r), None, None)?; Ok(r) } }
    pub fn run(&self, name: &str, args: &[VARIANT]) -> Result<VARIANT> { self.call(name, DISPATCH_METHOD, args) }
    pub fn get(&self, name: &str, args: &[VARIANT]) -> Result<VARIANT> { self.call(name, DISPATCH_METHOD | DISPATCH_PROPERTYGET, args) }
    pub fn obj(&self, name: &str, args: &[VARIANT]) -> Result<Obj> { Ok(Obj(IDispatch::try_from(&self.get(name, args)?)?)) }
    pub fn text(&self, name: &str) -> String { self.get(name, &[]).ok().and_then(|v| BSTR::try_from(&v).ok()).map(|b| String::from_utf16_lossy(&b)).unwrap_or_default() }
}
pub fn yes(v: &VARIANT) -> bool { bool::try_from(v).unwrap_or(false) }
#[allow(unused)] type Unused = VARIANT_BOOL;

/// Files whose name contains the words, newest first, from the index Windows already keeps.
pub fn files(q: &str) -> Result<Vec<(String, String)>> {
    let safe: String = q.chars().filter(|c| !"%_[]".contains(*c)).collect::<String>().replace('\'', "''"); if safe.is_empty() { return Ok(vec![]); }
    let c = Obj::new(w!("ADODB.Connection"))?; c.run("Open", &[VARIANT::from(BSTR::from("Provider=Search.CollatorDSO;Extended Properties='Application=Windows'"))])?;
    let r = Obj(IDispatch::try_from(&c.run("Execute", &[VARIANT::from(BSTR::from(format!("SELECT TOP 6 System.ItemNameDisplay, System.ItemPathDisplay FROM SYSTEMINDEX WHERE SCOPE='file:' AND System.ItemNameDisplay LIKE '%{safe}%' AND System.FileExtension <> '.lnk' ORDER BY System.DateModified DESC")))])?)?);
    let mut l = vec![]; while !yes(&r.get("EOF", &[])?) { let f = r.obj("Fields", &[])?; let g = |i: i32| f.obj("Item", &[VARIANT::from(i)]).map(|x| x.text("Value")).unwrap_or_default(); let (n, p) = (g(0), g(1)); if std::path::Path::new(&p).exists() { l.push((n, p)); } r.run("MoveNext", &[])?; } let _ = c.run("Close", &[]); Ok(l)
}
/// The folder shown by each open File Explorer window.
pub fn folders() -> Vec<(isize, String)> {
    (|| -> Result<Vec<_>> { let s = Obj::new(w!("Shell.Application"))?.obj("Windows", &[])?; let n = i32::try_from(&s.get("Count", &[])?)?; let mut l = vec![]; for i in 0..n { if let Ok(w) = s.obj("Item", &[VARIANT::from(i)]) { let u = w.text("LocationURL"); if let Some(p) = u.strip_prefix("file:") { let h = w.get("HWND", &[]).ok().and_then(|v| i64::try_from(&v).ok().or_else(|| i32::try_from(&v).ok().map(|x| x as i64))).unwrap_or(0); l.push((h as isize, plain(p))); } } } Ok(l) })().unwrap_or_default()
}
fn plain(u: &str) -> String { let u = if let Some(r) = u.strip_prefix("///") { r.to_string() } else { u.to_string() }; let b = u.as_bytes(); let mut o = vec![]; let mut i = 0; while i < b.len() { if b[i] == b'%' && i + 2 < b.len() && let Ok(v) = u8::from_str_radix(&u[i + 1..i + 3], 16) { o.push(v); i += 3; } else { o.push(b[i]); i += 1; } } String::from_utf8_lossy(&o).replace('/', "\\") }
