use std::{env, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-env-changed=EFISHIENT_WIDGET_WINMD");
    let metadata = env::var("EFISHIENT_WIDGET_WINMD")
        .expect("Set EFISHIENT_WIDGET_WINMD to the installed Microsoft.Windows.Widgets.winmd");
    println!("cargo:rerun-if-changed={metadata}");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("providers.rs");
    windows_bindgen::bindgen([
        "--in",
        "default",
        &metadata,
        "--out",
        out.to_str().unwrap(),
        "--reference",
        "windows",
        "--filter",
        "Microsoft.Windows.Widgets.Providers.IWidgetProvider",
        "Microsoft.Windows.Widgets.Providers.WidgetContext",
        "Microsoft.Windows.Widgets.Providers.IWidgetContext",
        "Microsoft.Windows.Widgets.Providers.WidgetActionInvokedArgs",
        "Microsoft.Windows.Widgets.Providers.IWidgetActionInvokedArgs",
        "Microsoft.Windows.Widgets.Providers.WidgetContextChangedArgs",
        "Microsoft.Windows.Widgets.Providers.IWidgetContextChangedArgs",
        "Microsoft.Windows.Widgets.WidgetSize",
        "--flat",
        "--implement",
        "--no-allow",
    ])
    .unwrap();
}
