//! JavaScript transport and DOM boundary.
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
extern "C" {
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(catch, js_namespace = GalGearBridge)]
    fn scan_event(detail: &str) -> Result<(), wasm_bindgen::JsValue>;
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_namespace = GalGearBridge, js_name = report_panic)]
    pub(crate) fn report_panic(message: &str);
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_namespace = GalGearBridge)]
    pub(crate) fn local_date(seconds: f64) -> String;
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_namespace = GalGearBridge)]
    pub(crate) fn local_date_time(seconds: f64) -> String;
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_namespace = GalGearBridge)]
    pub(crate) fn local_today() -> String;
    #[cfg(not(test))]
    #[wasm_bindgen(js_namespace = GalGearBridge)]
    pub(crate) fn render(html: &str);
    #[cfg(not(test))]
    #[wasm_bindgen(js_namespace = GalGearBridge)]
    pub(crate) fn reset_scroll();
    #[cfg(not(test))]
    #[wasm_bindgen(js_namespace = GalGearBridge)]
    pub(crate) fn request(id: u32, command: &str, payload: &str);
    #[cfg(not(test))]
    #[wasm_bindgen(js_namespace = GalGearBridge)]
    pub(crate) fn schedule_toast_expiry(token: u32, milliseconds: u32);
    #[wasm_bindgen(js_namespace = GalGearBridge)]
    pub(crate) fn schedule_download_notice_expiry(token: u32, milliseconds: u32);
}

#[cfg(test)]
thread_local! {
    static REQUESTS: std::cell::RefCell<Vec<(u32, String, String)>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
pub(crate) fn request(id: u32, command: &str, payload: &str) {
    REQUESTS.with(|requests| {
        requests
            .borrow_mut()
            .push((id, command.into(), payload.into()))
    });
}

#[cfg(test)]
pub(crate) fn take_requests() -> Vec<(u32, String, String)> {
    REQUESTS.with(|requests| std::mem::take(&mut *requests.borrow_mut()))
}

#[cfg(test)]
pub(crate) fn schedule_toast_expiry(_token: u32, _milliseconds: u32) {}

#[cfg(test)]
pub(crate) fn reset_scroll() {}

// Native event-routing tests exercise state changes without a browser DOM.
#[cfg(test)]
pub(crate) fn render(_html: &str) {}

/// 仅传递固定事件名、计数和内部 ID，诊断通道故障不影响操作。
pub(crate) fn scan_trace(detail: std::fmt::Arguments<'_>) {
    #[cfg(target_arch = "wasm32")]
    let _ = scan_event(&detail.to_string());
    #[cfg(not(target_arch = "wasm32"))]
    let _ = detail;
}
