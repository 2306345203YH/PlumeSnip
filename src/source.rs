use windows::{
    Win32::{
        Foundation::HWND,
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize,
        },
        UI::Accessibility::*,
    },
    core::{Result, VARIANT},
};

/// Optional MHT attribution. Only examine browser chrome, never input fields in web pages.
pub fn page_url(hwnd: isize) -> Option<String> {
    if hwnd == 0 {
        return None;
    }
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
        let url = browser_address(HWND(hwnd as _));
        CoUninitialize();
        url.ok().flatten()
    }
}

fn browser_address(hwnd: HWND) -> Result<Option<String>> {
    unsafe {
        let automation: IUIAutomation =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let root = automation.ElementFromHandle(hwnd)?;
        let class = root.CurrentClassName()?.to_string();
        if !matches!(
            class.as_str(),
            "Chrome_WidgetWin_1" | "MozillaWindowClass" | "IEFrame"
        ) {
            return Ok(None);
        }
        let edit = automation.CreatePropertyCondition(
            UIA_ControlTypePropertyId,
            &VARIANT::from(UIA_EditControlTypeId.0),
        )?;
        let walker = automation.ControlViewWalker()?;
        let mut pending = vec![root];
        while let Some(node) = pending.pop() {
            match node.CurrentControlType()? {
                kind if kind == UIA_DocumentControlTypeId => continue,
                kind if kind == UIA_ToolBarControlTypeId => {
                    let fields = node.FindAll(TreeScope_Descendants, &edit)?;
                    for i in 0..fields.Length()? {
                        let field = fields.GetElement(i)?;
                        let name = field.CurrentName()?.to_string().to_lowercase();
                        if !name.contains("地址")
                            && !name.contains("address")
                            && !name.contains("网址")
                        {
                            continue;
                        }
                        let value: IUIAutomationValuePattern =
                            field.GetCurrentPatternAs(UIA_ValuePatternId)?;
                        let url = value.CurrentValue()?.to_string();
                        if (url.starts_with("https://") || url.starts_with("http://"))
                            && !url.contains(char::is_whitespace)
                        {
                            return Ok(Some(url));
                        }
                    }
                }
                _ => {
                    let mut child = walker.GetFirstChildElement(&node);
                    while let Ok(item) = child {
                        child = walker.GetNextSiblingElement(&item);
                        pending.push(item);
                    }
                }
            }
        }
        Ok(None)
    }
}
