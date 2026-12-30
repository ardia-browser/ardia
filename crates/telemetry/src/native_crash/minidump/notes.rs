const DELAY_LOADED: &[&str] = &[
    "advapi32.dll",
    "api-ms-win-core-synch-l1-2-0.dll",
    "api-ms-win-core-winrt-error-l1-1-0.dll",
    "api-ms-win-core-winrt-l1-1-0.dll",
    "api-ms-win-core-winrt-string-l1-1-0.dll",
    "bcrypt.dll",
    "bcryptprimitives.dll",
    "comctl32.dll",
    "comdlg32.dll",
    "credui.dll",
    "crypt32.dll",
    "cryptui.dll",
    "d3d11.dll",
    "d3d12.dll",
    "d3d9.dll",
    "dbghelp.dll",
    "dcomp.dll",
    "dhcpcsvc.dll",
    "dwmapi.dll",
    "dwrite.dll",
    "dxgi.dll",
    "dxva2.dll",
    "esent.dll",
    "fontsub.dll",
    "gdi32.dll",
    "hid.dll",
    "imagehlp.dll",
    "imm32.dll",
    "iphlpapi.dll",
    "mmdevapi.dll",
    "msi.dll",
    "ncrypt.dll",
    "netapi32.dll",
    "ole32.dll",
    "oleacc.dll",
    "oleaut32.dll",
    "pdh.dll",
    "propsys.dll",
    "psapi.dll",
    "rpcrt4.dll",
    "rstrtmgr.dll",
    "secur32.dll",
    "setupapi.dll",
    "shell32.dll",
    "shlwapi.dll",
    "uiautomationcore.dll",
    "urlmon.dll",
    "user32.dll",
    "userenv.dll",
    "usp10.dll",
    "uxtheme.dll",
    "wer.dll",
    "wevtapi.dll",
    "winhttp.dll",
    "wininet.dll",
    "winmm.dll",
    "winspool.drv",
    "wintrust.dll",
    "winusb.dll",
    "ws2_32.dll",
    "wsock32.dll",
    "wtsapi32.dll",
];

pub(super) fn delay_loaded(written: &str) -> &'static str {
    DELAY_LOADED
        .iter()
        .find(|name| name.eq_ignore_ascii_case(written))
        .map_or("other", |name| name)
}

pub(super) fn fatal_place(logged: &str) -> Option<String> {
    let (place, _) = logged.split_once(": ")?;
    let place = place.rsplit(['/', '\\']).next()?;
    crate::sanitize::is_source_place(place).then(|| place.to_owned())
}
