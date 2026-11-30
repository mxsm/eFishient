// Compile the projection against the installed SDK. This probe registers no COM server.
#[allow(
    dead_code,
    non_snake_case,
    non_camel_case_types,
    non_upper_case_globals,
    unsafe_op_in_unsafe_fn
)]
mod providers {
    include!(concat!(env!("OUT_DIR"), "/providers.rs"));
}

use providers::{
    IWidgetProvider, IWidgetProvider_Impl, WidgetActionInvokedArgs, WidgetContext,
    WidgetContextChangedArgs,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use windows::Win32::System::Com::IClassFactory;
use windows_core::{HSTRING, Interface, Ref, Result, implement};

#[implement(IWidgetProvider)]
struct Probe(Arc<AtomicBool>);

// Invoke a real projected vtable locally. All test objects have process lifetime only.
#[allow(non_snake_case)]
impl IWidgetProvider_Impl for Probe_Impl {
    fn CreateWidget(&self, _: Ref<WidgetContext>) -> Result<()> {
        Ok(())
    }
    fn DeleteWidget(&self, _: &HSTRING, _: &HSTRING) -> Result<()> {
        Ok(())
    }
    fn OnActionInvoked(&self, _: Ref<WidgetActionInvokedArgs>) -> Result<()> {
        Ok(())
    }
    fn OnWidgetContextChanged(&self, _: Ref<WidgetContextChangedArgs>) -> Result<()> {
        Ok(())
    }
    fn Activate(&self, _: Ref<WidgetContext>) -> Result<()> {
        Ok(())
    }
    fn Deactivate(&self, id: &HSTRING) -> Result<()> {
        self.0.store(id == "efishient-probe", Ordering::SeqCst);
        Ok(())
    }
}

fn main() -> Result<()> {
    let called = Arc::new(AtomicBool::new(false));
    let interface: IWidgetProvider = Probe(Arc::clone(&called)).into();
    interface.Deactivate(&HSTRING::from("efishient-probe"))?;
    assert!(called.load(Ordering::SeqCst));
    println!("IWidgetProvider {:?} · Deactivate OK", IWidgetProvider::IID);
    println!("IClassFactory   {:?}", IClassFactory::IID);
    Ok(())
}
